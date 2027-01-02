//! The link between a local folder and an Overleaf project: the persisted sync
//! state in `.research/overleaf.json`, its small setters, and the three ways a
//! link comes to exist — cloning a project, adopting a folder already on disk,
//! or publishing a local project as a new one.

use super::account::{ensure_user_id, load_session};
use super::api::{
    csrf_token, download_project_zip, fetch_remote_version, http_client, read_zip_entries, send_as,
    sync_host, DownloadProgress, JSON,
};
use super::case_collisions::set_aside;
use super::files::{
    excluded_in, has_conflict_markers, is_in_app_folder, is_latex_save_error_path,
    is_transient_pdf_render_path, prune_empty_parent_dirs, read_local_files, remove_base_copy,
    sha256_hex, write_base_copy, write_local_file, LocalFiles, OverleafIgnore, BASE_DIR,
    IGNORE_FILE,
};
use super::local_copies::remember_local_copy;
use super::review::HistoryFrom;
use crate::overleaf_rt::Permission;
use crate::project_fs::ProjectDir;
use crate::util::err;
use reqwest::header::{ACCEPT, COOKIE};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

mod unsettled;
mod via;

use unsettled::read_unsettled;
pub(super) use unsettled::Unsettled;
use via::GIT_SYNC_NO_LIVE;
pub use via::{set_sync_via, sync_via, SyncVia};

pub(super) const STATE_DIR: &str = ".research";
pub(super) const STATE_FILE: &str = "overleaf.json";
pub(super) const PAUSED: &str =
    "Syncing is paused for this project. Resume it in Settings → Overleaf.";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverleafLink {
    pub project_id: String,
    pub project_name: String,
    pub host: String,
    pub last_sync: Option<String>,
    /// Linked, but not syncing until it is resumed.
    pub paused: bool,
    /// How the project's files travel to and from Overleaf.
    pub sync_via: SyncVia,
    /// The role Overleaf last reported for this account (`owner`,
    /// `readAndWrite`, `review`, `readOnly`), from the dashboard or a channel
    /// join. It outlives both, so it can be older than the account's role now.
    pub permission: Option<String>,
    /// Per-project opt-in: tag this account's own edits with `meta.tc` so they
    /// appear as suggestions in Overleaf Review (never mutates Overleaf's
    /// project-wide `trackChangesState` for co-authors).
    #[serde(default)]
    pub sync_track_changes: bool,
    /// When `sync_track_changes` is on, automatically push Agent edits as
    /// Overleaf suggestions too (under this account). When off, Agent edits
    /// stay local until explicitly moved with "Move to Overleaf".
    #[serde(default)]
    pub auto_move_agent_edits: bool,
    /// Cached result of the last Track Changes capability check
    /// (`supported`, `unsupported`, or `unknown`).
    #[serde(default)]
    pub track_changes_capability: Option<String>,
    /// RFC 3339 timestamp of the last Track Changes capability check.
    #[serde(default)]
    pub track_changes_checked_at: Option<String>,
    /// Files the user chose to keep local ("Track new edits only") when
    /// enabling Overleaf Review sync, held across restarts until cleared or promoted.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unpromoted_track_changes_paths: Vec<String>,
    /// Subset of `unpromoted_track_changes_paths` whose local changes were
    /// accepted in Lattice without being promoted to Overleaf.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub accepted_unpromoted_paths: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SyncState {
    pub host: String,
    pub project_id: String,
    pub project_name: String,
    /// Root entity returned by realtime `joinProject`. Per-file REST uploads
    /// require it; the ordinary project HTTP pages do not expose it.
    #[serde(default)]
    pub root_folder_id: Option<String>,
    /// When the last sync ended, on this Mac's clock, as the apps show it.
    #[serde(default)]
    pub last_sync: Option<String>,
    /// The same moment on Overleaf's clock (Unix ms, `clock::now_ms`), where
    /// the agreed copy stands in history when no version says so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agreed_at: Option<i64>,
    /// Newest history version seen on Overleaf at the last sync. Comparing a
    /// cheap probe against this is what lets live mode poll every few seconds
    /// without downloading the project each time.
    #[serde(default)]
    pub remote_version: Option<i64>,
    /// The history version the last sync downloaded its copy at, kept even
    /// when uploads leave `remote_version` unknown: changes from here on are
    /// not in the agreed copy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agreed_version: Option<i64>,
    /// Whether `files` says exactly what Overleaf's copy at `agreed_version`
    /// holds, so a sync may stand it in for a download (see
    /// `sync::changes::remote_copy`): `Some` lists the paths that differ and
    /// why (see [`Unsettled`]). A sync fetches each again unless it is still
    /// live. `None` when anything else differs — a local edit held back, an
    /// edit that landed mid-sync, a deletion left standing — until a download
    /// settles it again; or `Some` with those marked [`Unsettled::Download`]
    /// while a file is held for a rename, so its window is kept.
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "read_unsettled")]
    pub unsettled: Option<BTreeMap<String, Unsettled>>,
    /// What this account may do to the project, as Overleaf last reported it.
    /// Absent on projects linked before this was recorded (see
    /// [`SyncState::access`]).
    #[serde(default)]
    pub permission: Option<String>,
    /// Overleaf's main document (its `rootDoc_id`, as a path) as the live
    /// channel last reported it; see `root_document::record_root_document`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_document: Option<String>,
    /// Relative path (forward slashes) → sha256 hex of the content at the
    /// last successful sync.
    #[serde(default)]
    pub files: BTreeMap<String, String>,
    /// Syncing is switched off for this project, but everything needed to
    /// switch it back on is kept — including `files`, the common ancestor a
    /// resumed sync merges against. Deleting the link instead would throw that
    /// away, and reconnecting afterwards could only offer conflict copies.
    #[serde(default)]
    pub paused: bool,
    /// Explicit local moves, replayed by entity id before content sync. Keep
    /// these across offline edits and restarts rather than inferring identity
    /// from identical bytes (two different files may have the same content).
    #[serde(default)]
    pub pending_relocations: Vec<PendingRelocation>,
    /// Paths whose download would have emptied or gutted the local file
    /// without Overleaf's history confirming the change.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub refused: BTreeMap<String, Refusal>,
    /// Files the last sync held back still marked up from an earlier
    /// conflict (see `OverleafSyncResult::unresolved_conflicts`), so each is
    /// reported once when it starts being held, not on every later sync.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unresolved_conflicts: Vec<String>,
    /// Paths Lattice itself last wrote to Overleaf (a sync's upload or live
    /// operations, a realtime checkpoint, a replayed move), with where in
    /// history that write ends.
    /// Overleaf's history records those writes like anyone's, but they can
    /// never confirm a download that would wipe the file out.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub own_writes: BTreeMap<String, HistoryFrom>,
    /// The paths on Overleaf the writer's `.overleafignore` leaves out, as of
    /// the last look at Overleaf's tree, each with where in history this copy
    /// and Overleaf's last agreed on it: `None` for a file never synced here
    /// (a co-author's), or one Overleaf had changed by the time it was left
    /// out. Removing one from Overleaf goes ahead only from an agreement, and
    /// only if nobody changed it there since (`remove_ignored`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub ignored_on_overleaf: BTreeMap<String, Option<HistoryFrom>>,
    /// The `.overleafignore` this table was agreed under
    /// (`OverleafIgnore::fingerprint`). While the rules differ, the table
    /// cannot stand in for Overleaf's copy: a path they now bring back may
    /// have changed there while it was left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ignore_rules: Option<String>,
    /// How this project's files travel. Only [`SyncVia::Git`] changes anything
    /// stored here: the table above is the REST sync's, left as it was so
    /// switching back resumes from the last common ancestor.
    #[serde(default, skip_serializing_if = "SyncVia::is_rest")]
    pub sync_via: SyncVia,
    /// Per-project opt-in to tag this account's own edits with `meta.tc`.
    #[serde(default)]
    pub sync_track_changes: bool,
    /// Per-project opt-in to auto-move Agent edits to Overleaf suggestions.
    #[serde(default)]
    pub auto_move_agent_edits: bool,
    /// Last observed Overleaf Track Changes capability (`supported`,
    /// `unsupported`, `unknown`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub track_changes_capability: Option<String>,
    /// RFC 3339 timestamp when `track_changes_capability` was last checked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub track_changes_checked_at: Option<String>,
    /// Files kept local via "Track new edits only" while Overleaf Review sync is on.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unpromoted_track_changes_paths: Vec<String>,
    /// Subset of `unpromoted_track_changes_paths` accepted locally without promoting.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub accepted_unpromoted_paths: Vec<String>,
}

/// One download kept out of a local file (see `SyncState::refused`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct Refusal {
    /// Where the agreed copy stood at the first refusal (`None`: there was
    /// none). History from then on can still confirm the change, even when
    /// one check could not read it.
    pub since: Option<HistoryFrom>,
    /// sha256 hex of the Overleaf copy refused, so the same download is
    /// reported once rather than on every sync.
    pub remote: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct PendingRelocation {
    pub from: String,
    pub to: String,
    #[serde(default)]
    pub entity_id: Option<String>,
}

impl SyncState {
    fn linked(
        host: String, project_id: &str, project_name: &str, permission: Option<&str>,
    ) -> Self {
        SyncState {
            host,
            project_id: project_id.to_string(),
            project_name: project_name.to_string(),
            permission: permission.map(str::to_string),
            ..Default::default()
        }
    }

    /// What this account may do, read with the realtime channel's own rule.
    ///
    /// Older links did not persist a permission. Treating that unknown state as
    /// writable lets an automatic sync attempt mutations before the realtime
    /// channel has refreshed the account's current role, so it reads as
    /// [`Permission::Unknown`] and fails closed. Incoming work may still be
    /// pulled; outgoing work stays local until a fresh owner/editor permission
    /// is recorded.
    pub(super) fn access(&self) -> Permission {
        Permission::parse(self.permission.as_deref())
    }

    /// Take the title Overleaf now reports. The title is only what the app
    /// shows: everything the link does goes by `project_id`, and the folder
    /// keeps the name it was given. Returns whether anything changed.
    fn retitle(&mut self, title: Option<&str>) -> bool {
        let Some(title) = title.map(str::trim).filter(|title| !title.is_empty()) else {
            return false;
        };
        if self.project_name == title {
            return false;
        }
        self.project_name = title.to_string();
        true
    }

    fn link(self) -> OverleafLink {
        let SyncState {
            project_id,
            project_name,
            host,
            last_sync,
            paused,
            sync_via,
            permission,
            sync_track_changes,
            auto_move_agent_edits,
            track_changes_capability,
            track_changes_checked_at,
            unpromoted_track_changes_paths,
            accepted_unpromoted_paths,
            ..
        } = self;
        OverleafLink {
            project_id,
            project_name,
            host,
            last_sync,
            paused,
            sync_via,
            permission,
            sync_track_changes,
            auto_move_agent_edits,
            track_changes_capability,
            track_changes_checked_at,
            unpromoted_track_changes_paths,
            accepted_unpromoted_paths,
        }
    }

    /// The root folder id uploads need, once realtime has supplied it.
    pub fn root_folder(&self) -> Result<&str, String> {
        self.root_folder_id.as_deref().ok_or_else(
            || match crate::overleaf_rt::last_connect_failure(&self.project_id) {
                Some(reason) => format!("Overleaf's live connection failed: {reason}"),
                None => "Overleaf is still preparing file uploads. Try syncing again in a moment."
                    .to_string(),
            },
        )
    }
}

pub(super) fn now_iso() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true).to_string()
}

pub(super) fn state_path(root: &Path) -> PathBuf {
    root.join(STATE_DIR).join(STATE_FILE)
}

pub(super) fn load_state(root: &Path) -> Result<SyncState, String> {
    let raw = fs::read_to_string(state_path(root))
        .map_err(|_| "This project is not linked to an Overleaf project.".to_string())?;
    serde_json::from_str(&raw).map_err(|e| format!("Could not read {STATE_DIR}/{STATE_FILE}: {e}"))
}

pub(super) fn save_state(root: &Path, state: &SyncState) -> Result<(), String> {
    fs::create_dir_all(root.join(STATE_DIR)).map_err(err)?;
    let body = serde_json::to_string_pretty(state).map_err(err)?;
    ProjectDir::open(root)?
        .atomic_write(&format!("{STATE_DIR}/{STATE_FILE}"), (body + "\n").as_bytes())
}

/// Serialize read-modify-write updates to `.research/overleaf.json` per
/// canonical project root so concurrent preference, capability, and channel
/// metadata writes cannot clobber each other.
pub(super) fn with_state_lock<T>(root: &Path, f: impl FnOnce() -> T) -> T {
    static LOCKS: OnceLock<Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>> = OnceLock::new();
    let key = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let lock = {
        let mut map = LOCKS
            .get_or_init(|| Mutex::new(HashMap::new()))
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        map.entry(key).or_insert_with(|| Arc::new(Mutex::new(()))).clone()
    };
    let _guard = lock.lock().unwrap_or_else(|poison| poison.into_inner());
    f()
}

/// Reload, mutate, and atomically save `.research/overleaf.json` only if it
/// is still linked to `expected_project_id`.
pub(super) fn update_state_for_project(
    root: &Path, expected_project_id: &str, f: impl FnOnce(&mut SyncState),
) -> Result<(), String> {
    with_state_lock(root, || {
        let mut state = load_state(root)?;
        if state.project_id != expected_project_id {
            return Err("This project was relinked while syncing.".to_string());
        }
        f(&mut state);
        save_state(root, &state)
    })
}

/// Called while the structural mutation/sync lease is held. Failure must
/// roll back the local move, otherwise the next sync sees a deletion.
pub fn record_relocation(root: &Path, from: &str, to: &str) -> Result<(), String> {
    if from == to || !state_entry_exists(root) {
        return Ok(());
    }
    with_state_lock(root, || {
        let mut state = load_state(root)?;
        let relocation =
            PendingRelocation { from: from.to_string(), to: to.to_string(), entity_id: None };
        state.pending_relocations.push(relocation);
        save_state(root, &state)
    })
}

pub fn project_link(root: &Path) -> Result<Option<OverleafLink>, String> {
    if !state_entry_exists(root) {
        return Ok(None);
    }
    Ok(Some(load_state(root)?.link()))
}

/// Stop or restart syncing this project, keeping the link either way.
///
/// Pausing is not unlinking: the state file and the base copies stay, so
/// resuming picks up as an ordinary sync against the last common ancestor —
/// edits made on either side while it was paused merge line by line, and only
/// genuinely overlapping ones need a person.
pub fn set_paused(root: &Path, paused: bool) -> Result<(), String> {
    with_state_lock(root, || {
        let mut state = load_state(root)?;
        state.paused = paused;
        save_state(root, &state)
    })
}

/// Enable or disable per-project Overleaf Review sync (only tags this
/// account's own edits with `meta.tc`).
mod track_changes;
mod transfer;

pub use track_changes::{
    record_track_changes_capability_for_project, set_auto_move_agent_edits,
    set_auto_move_agent_edits_for_project, set_sync_track_changes,
    set_sync_track_changes_for_project, set_sync_track_changes_with_unpromoted,
    set_sync_track_changes_with_unpromoted_for_project, set_unpromoted_and_accepted_paths,
    set_unpromoted_track_changes_paths,
};
pub use transfer::{
    adopt_project, adopt_project_checked, clone_fresh_project, clone_project, clone_target,
    download_folders, publish_project, reopen_local_copy, CloneFreshOutcome, CloneTarget,
};
/// Record what Overleaf says this account may do, so syncing can respect it
/// even when the realtime channel is not connected.
pub fn set_permission(root: &Path, permission: &str) -> Result<(), String> {
    with_state_lock(root, || {
        let mut state = load_state(root)?;
        if state.permission.as_deref() == Some(permission) {
            return Ok(());
        }
        state.permission = Some(permission.to_string());
        save_state(root, &state)
    })
}

/// Record upload metadata available only from realtime `joinProject`.
///
/// This is persisted before the frontend treats the channel as live, so the
/// first automatic sync can upload new files without racing the socket join.
pub fn set_realtime_metadata(
    root: &Path, root_folder_id: &str, permission: &str, project_name: Option<&str>,
) -> Result<(), String> {
    let root_folder_id = root_folder_id.trim();
    if root_folder_id.is_empty() {
        return Err("Overleaf's project join returned no root folder id.".to_string());
    }
    with_state_lock(root, || {
        let mut state = load_state(root)?;
        // A join that names no role is no evidence the role changed: keep the one
        // already recorded (the frontend's `overleaf_set_permission` follows the
        // same rule). Overwriting a known editor role with "unknown" would hold
        // every pending move back until some later join named the role again.
        let permission = match Permission::parse(Some(permission)) {
            Permission::Unknown => state.permission.clone(),
            _ => Some(permission.to_string()),
        };
        let retitled = state.retitle(project_name);
        if !retitled
            && state.root_folder_id.as_deref() == Some(root_folder_id)
            && state.permission == permission
        {
            return Ok(());
        }
        state.root_folder_id = Some(root_folder_id.to_string());
        state.permission = permission;
        save_state(root, &state)
    })
}

/// Like [`set_realtime_metadata`], but refuses to write inside the state lock
/// if the folder was relinked to a different Overleaf project meanwhile.
pub fn set_realtime_metadata_for_project(
    root: &Path, expected_project_id: &str, root_folder_id: &str, permission: &str,
    project_name: Option<&str>,
) -> Result<(), String> {
    let root_folder_id = root_folder_id.trim();
    if root_folder_id.is_empty() {
        return Err("Overleaf's project join returned no root folder id.".to_string());
    }
    with_state_lock(root, || {
        let mut state = load_state(root)?;
        if state.project_id != expected_project_id {
            return Err("The project changed before Overleaf could finish connecting.".to_string());
        }
        let permission = match Permission::parse(Some(permission)) {
            Permission::Unknown => state.permission.clone(),
            _ => Some(permission.to_string()),
        };
        let retitled = state.retitle(project_name);
        if !retitled
            && state.root_folder_id.as_deref() == Some(root_folder_id)
            && state.permission == permission
        {
            return Ok(());
        }
        state.root_folder_id = Some(root_folder_id.to_string());
        state.permission = permission;
        save_state(root, &state)
    })
}

/// What the realtime channel needs to open a connection for this project:
/// (host, cookie, project id, our account id).
pub fn realtime_config(
    config_dir: &Path, root: &Path,
) -> Result<(String, String, String, Option<String>), String> {
    let mut session = load_session(config_dir)?;
    let state = load_state(root)?;
    if state.paused {
        return Err(PAUSED.to_string());
    }
    if state.sync_via == SyncVia::Git {
        return Err(GIT_SYNC_NO_LIVE.to_string());
    }
    let host = sync_host(&state, &session)?;
    let user_id = ensure_user_id(config_dir, &mut session);
    Ok((host, session.cookie, state.project_id, user_id))
}

// ---- Opening a project from Overleaf -----------------------------------------

use transfer::state_entry_exists;
#[cfg(test)]
mod tests;
