//! Carrying out a deletion made here on Overleaf too, once the writer chose to.
//!
//! A sync only reports such a file (`skipped_remote_deletes`) when Overleaf
//! still held exactly the agreed copy. The removal itself comes later, after
//! the setting or a confirmation dialog that may have stayed open for minutes
//! while a co-author kept editing. So the report is evidence about the past
//! only: right before the removal, Overleaf's history is read again, and any
//! change to the path since the agreed copy keeps the file there.

use super::{agreed_copy, sync_client};
use crate::overleaf::api::Remote;
use crate::overleaf::files::{disk_path, validate_inventory_path};
use crate::overleaf::review::{delete_entity, history_since, HistoryFrom};
use serde::Serialize;
use std::path::Path;

/// What became of one removal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RemoteDelete {
    Deleted,
    /// Someone changed it on Overleaf after the copy the deletion was judged
    /// against. The next sync brings their version back here.
    ChangedOnOverleaf,
    /// It exists here again, so there is no deletion left to carry out.
    BackHere,
    /// Left out by `.overleafignore` while Overleaf's copy differed from the
    /// one this copy last agreed on, or never synced here at all: a
    /// co-author's work Lattice cannot vouch for, so it stays on Overleaf.
    NotAgreed,
}

/// Remove `path` (entity `entity_id`) from Overleaf, unless Overleaf changed
/// it since the last agreed copy or it has come back here.
///
/// Every change to the path counts, Lattice's own included. The reporting
/// sync's agreed copy already postdates earlier uploads (the file was absent
/// here, so that sync pushed nothing to it), and a live-mode leave checkpoint
/// records its own write as a wall-clock time with minutes of slack that would
/// hide a co-author's edit. A false refusal costs one sync and a new decision,
/// never a lost edit.
///
/// An unreadable history is an error, not a removal: the file left on
/// Overleaf can be removed later, a co-author's edit cannot be unremoved
/// except by digging through Overleaf's history.
pub fn delete_unchanged(
    config_dir: &Path, root: &Path, path: &str, kind: &str, entity_id: &str,
) -> Result<RemoteDelete, String> {
    if disk_path(root, path).exists() {
        return Ok(RemoteDelete::BackHere);
    }
    let remote = Remote::open(config_dir, root)?;
    let from = agreed_copy(&remote.state);
    if changed_since(&remote, path, from)? {
        return Ok(RemoteDelete::ChangedOnOverleaf);
    }
    delete_entity(config_dir, root, kind, entity_id)?;
    Ok(RemoteDelete::Deleted)
}

/// Whether Overleaf's history shows a change to `path` after `from`: to it,
/// to a folder above it (which Overleaf records under the folder's name
/// only), or for a folder, to anything in it.
fn changed_since(remote: &Remote, path: &str, from: Option<HistoryFrom>) -> Result<bool, String> {
    let within = |inner: &str, outer: &str| {
        inner.strip_prefix(outer).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    };
    let touches = |changed: &String| within(path, changed) || within(changed, path);
    let client = sync_client()?;
    let history = history_since(remote, &client, |update| update.after(from))
        .map_err(|error| format!("Could not check whether {path} changed on Overleaf: {error}"))?;
    Ok(history.iter().any(|update| update.paths.iter().any(touches)))
}

/// Remove from Overleaf `path` (entity `entity_id`, a file or a folder),
/// which the writer's `.overleafignore` leaves out of sync and so stays here:
/// the explicit Remove from Overleaf after Don't sync to Overleaf.
///
/// Its copy here is never touched. The rules no longer let a sync bring a
/// co-author's later edit down, so the check is stricter than
/// [`delete_unchanged`]'s: every file of it Overleaf has must be one this copy
/// had agreed on when it was left out (`SyncState::ignored_on_overleaf`), and
/// Overleaf's history must show no change to it, or inside it, since. Anything
/// else leaves it on Overleaf. A folder that still holds a file that syncs
/// (one a `!` pattern brings back) is refused: removing it there would take
/// that file too, and the next sync would then delete it here.
pub fn remove_ignored(
    config_dir: &Path, root: &Path, path: &str, kind: &str, entity_id: &str,
) -> Result<RemoteDelete, String> {
    validate_inventory_path(path)?;
    let remote = Remote::open(config_dir, root)?;
    if !remote.ignore.matches(path, kind == "folder") {
        return Err(format!(
            "{path} still syncs with Overleaf. Delete it here to remove it there too."
        ));
    }
    let inside = |entry: &str| {
        entry.strip_prefix(path).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    };
    if remote.state.files.keys().any(|entry| inside(entry)) {
        return Err(format!(
            "{path} still holds files that sync with Overleaf. Remove the files left out one by one."
        ));
    }
    let files: Vec<&Option<HistoryFrom>> = (remote.state.ignored_on_overleaf.iter())
        .filter(|(entry, _)| inside(entry))
        .map(|(_, since)| since)
        .collect();
    if files.is_empty() || files.iter().any(|since| since.is_none()) {
        return Ok(RemoteDelete::NotAgreed);
    }
    let mut froms: Vec<HistoryFrom> = files.into_iter().flatten().copied().collect();
    froms.dedup();
    for from in froms {
        if changed_since(&remote, path, Some(from))? {
            return Ok(RemoteDelete::ChangedOnOverleaf);
        }
    }
    delete_entity(config_dir, root, kind, entity_id)?;
    Ok(RemoteDelete::Deleted)
}
