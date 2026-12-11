//! Keeps a project's bibliographies behind the writer's review while the
//! built-in agent runs without the sandbox that would refuse its `.bib`
//! writes (`synara::bibliography_guard`: Windows, Linux without bubblewrap,
//! FUSE or user namespaces, or a project in a folder the sandbox leaves open).
//!
//! The rule, per project: when a turn ends, every `.bib` holds what it held
//! when the turn began, plus what Lattice itself wrote since, plus the
//! entries the writer then accepts in review. Any other change is put back
//! and kept as a [`HeldChange`] until the writer accepts or discards it.
//!
//! Lattice's own writes are the ones that reach [`note_write`] or
//! [`note_move`]: every `ProjectDir` mutation, and the few writers that go to
//! disk without it. A Lattice write that starts from the file's current text
//! calls [`settle`] first, or the agent's direct edit would ride along and
//! become the baseline.
//!
//! This is an after-the-fact check, not a block: during the turn a build
//! reads the agent's text. Overleaf's sync leaves bibliographies alone
//! meanwhile ([`guarding`]).
//!
//! The turn's starting contents are kept in Lattice's data folder, so a turn
//! cut short by a crash is settled when the project next opens ([`pending`]).

use crate::project_fs::ProjectDir;
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// Bibliographies are small; past this many, the rest are not read, and so
/// neither put back nor deleted.
const MAX_BIBLIOGRAPHIES: usize = 2_000;
const FOLDER: &str = "agent-bib-guard";

/// One bibliography the agent changed by a route Lattice does not own, as it
/// stood before (`baseline`) and as the agent left it (`agent`). `None` is
/// no file there. A file changed in two turns is held twice.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HeldChange {
    /// Of the path and both texts, so the same change is held once.
    pub id: String,
    pub path: String,
    pub baseline: Option<String>,
    pub agent: Option<String>,
}

/// The bibliographies at one moment, by project-relative path.
#[derive(Clone, Default, Serialize, Deserialize)]
struct Snapshot {
    /// What each held, base64 in the journal; `None` is no file.
    files: BTreeMap<String, Option<String>>,
    /// There, but not read: never put back, never deleted.
    unknown: BTreeSet<String>,
    /// Left by a put-back that failed: only `files` are still to be put back,
    /// and a file not listed is not the turn's.
    partial: bool,
}

impl Snapshot {
    fn set(&mut self, path: String, read: std::io::Result<Vec<u8>>) {
        match read {
            Ok(bytes) => {
                self.unknown.remove(&path);
                self.files.insert(path, Some(STANDARD.encode(bytes)));
            }
            Err(error) if error.kind() == ErrorKind::NotFound => {
                self.unknown.remove(&path);
                self.files.insert(path, None);
            }
            Err(_) => {
                self.files.remove(&path);
                self.unknown.insert(path);
            }
        }
    }

    fn bytes(&self, path: &str) -> Option<Vec<u8>> {
        self.files.get(path)?.as_ref().and_then(|text| STANDARD.decode(text).ok())
    }
}

struct Turn {
    baseline: Snapshot,
    data_dir: PathBuf,
}

static TURNS: Mutex<BTreeMap<PathBuf, Turn>> = Mutex::new(BTreeMap::new());
/// Lets every `ProjectDir` write skip the lock while no turn is guarded.
static ACTIVE: AtomicUsize = AtomicUsize::new(0);
/// One begin, end, put-back or resolve at a time. Taken before `TURNS`, which
/// is never held across a write: a put-back's own writes reach `note_write`.
static LIFECYCLE: Mutex<()> = Mutex::new(());

fn turns() -> MutexGuard<'static, BTreeMap<PathBuf, Turn>> {
    TURNS.lock().unwrap_or_else(PoisonError::into_inner)
}

fn lifecycle() -> MutexGuard<'static, ()> {
    LIFECYCLE.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn is_bibliography(relative: &str) -> bool {
    relative.len() > 4
        && relative.get(relative.len() - 4..).is_some_and(|tail| tail.eq_ignore_ascii_case(".bib"))
}

/// Add the bibliographies under `folder` to `found`. Hidden folders hold
/// Lattice's own copies (Overleaf's sync base) and are not the project's.
fn visit(root: &Path, folder: &Path, found: &mut Snapshot) -> Result<(), String> {
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        // A subfolder that vanished or cannot be read holds nothing to guard.
        Err(_) if folder != root => return Ok(()),
        Err(error) => return Err(error.to_string()),
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Ok(kind) = entry.file_type() else { continue };
        if kind.is_symlink() || name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        if kind.is_dir() {
            if name != "node_modules" {
                visit(root, &path, found)?;
            }
        } else if is_bibliography(&name) {
            let relative = path
                .strip_prefix(root)
                .map_err(|error| error.to_string())?
                .components()
                .map(|part| part.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            if found.files.len() < MAX_BIBLIOGRAPHIES {
                found.set(relative, fs::read(&path));
            } else {
                found.unknown.insert(relative);
            }
        }
    }
    Ok(())
}

fn scan(root: &Path) -> Result<Snapshot, String> {
    let mut found = Snapshot::default();
    visit(root, root, &mut found)?;
    Ok(found)
}

fn key(root: &Path) -> String {
    crate::util::sha256_hex(root.to_string_lossy().as_bytes())
}

fn journal_path(data_dir: &Path, root: &Path) -> PathBuf {
    data_dir.join(FOLDER).join(format!("{}.turn.json", key(root)))
}

fn held_path(data_dir: &Path, root: &Path) -> PathBuf {
    data_dir.join(FOLDER).join(format!("{}.held.json", key(root)))
}

fn write_whole(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let folder = path.parent().ok_or("No data folder.")?;
    fs::create_dir_all(folder).map_err(|error| error.to_string())?;
    // Whole or not at all: a half-written journal would read as no turn.
    let temporary = folder.join(crate::util::atomic_write_temporary(path.as_os_str()));
    fs::write(&temporary, bytes).map_err(|error| error.to_string())?;
    fs::rename(&temporary, path).map_err(|error| error.to_string())
}

fn save_journal(journal: &Path, baseline: &Snapshot) -> Result<(), String> {
    write_whole(journal, &serde_json::to_vec(baseline).map_err(|error| error.to_string())?)
}

fn load_journal(journal: &Path) -> Option<Snapshot> {
    serde_json::from_str(&fs::read_to_string(journal).ok()?).ok()
}

fn read_held(data_dir: &Path, root: &Path) -> Vec<HeldChange> {
    fs::read_to_string(held_path(data_dir, root))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn write_held(data_dir: &Path, root: &Path, held: &[HeldChange]) -> Result<(), String> {
    let path = held_path(data_dir, root);
    if held.is_empty() {
        let _ = fs::remove_file(path);
        return Ok(());
    }
    write_whole(&path, &serde_json::to_vec(held).map_err(|error| error.to_string())?)
}

fn held_change(path: &str, baseline: Option<Vec<u8>>, agent: Option<Vec<u8>>) -> HeldChange {
    let text = |bytes: Option<Vec<u8>>| {
        bytes.map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
    };
    let (baseline, agent) = (text(baseline), text(agent));
    let id = crate::util::sha256_hex(
        serde_json::json!([path, baseline, agent]).to_string().as_bytes(),
    );
    HeldChange { id, path: path.to_string(), baseline, agent }
}

/// Put every bibliography that differs from `baseline` back (only `only`,
/// when given), keeping what was there for review first. A file that cannot
/// be written does not stop the rest: its baseline is returned, to retry.
fn put_back(
    data_dir: &Path, root: &Path, baseline: &Snapshot, only: Option<&str>,
) -> Result<Option<(Snapshot, String)>, String> {
    let now = scan(root)?;
    let created = now.files.keys().filter(|_| !baseline.partial);
    let paths: BTreeSet<&String> = baseline.files.keys().chain(created).collect();
    let mut changes = Vec::new();
    for path in paths {
        if only.is_some_and(|only| only != path.as_str())
            || baseline.unknown.contains(path)
            || now.unknown.contains(path)
        {
            continue;
        }
        let was = baseline.bytes(path);
        let is = now.bytes(path);
        if was != is {
            changes.push((path.clone(), was, is));
        }
    }
    if changes.is_empty() {
        return Ok(None);
    }
    let mut held = read_held(data_dir, root);
    for (path, was, is) in &changes {
        let change = held_change(path, was.clone(), is.clone());
        if !held.iter().any(|existing| existing.id == change.id) {
            held.push(change);
        }
    }
    write_held(data_dir, root, &held)?;
    let project = ProjectDir::open(root)?;
    let mut left = Snapshot { partial: true, ..Snapshot::default() };
    let mut failures = Vec::new();
    for (path, was, _) in changes {
        let written = match &was {
            Some(bytes) => project.atomic_write(&path, bytes),
            None => project.remove(&path),
        };
        if let Err(error) = written {
            failures.push(format!("{path}: {error}"));
            left.files.insert(path, was.map(|bytes| STANDARD.encode(bytes)));
        }
    }
    Ok((!failures.is_empty()).then(|| (left, failures.join("; "))))
}

/// Put the whole turn back and drop its journal, or keep in the journal what
/// could not be written.
fn finish(data_dir: &Path, root: &Path, baseline: &Snapshot) -> Result<(), String> {
    let journal = journal_path(data_dir, root);
    match put_back(data_dir, root, baseline, None)? {
        None => {
            let _ = fs::remove_file(journal);
            Ok(())
        }
        Some((left, error)) => {
            save_journal(&journal, &left)?;
            Err(format!("Could not put back {error}"))
        }
    }
}

/// Settle a turn whose process ended before it did.
fn recover(data_dir: &Path, root: &Path) -> Result<(), String> {
    if turns().contains_key(root) {
        return Ok(());
    }
    match load_journal(&journal_path(data_dir, root)) {
        Some(left) => finish(data_dir, root, &left),
        None => Ok(()),
    }
}

/// What the writer has yet to accept or discard in `root`, after settling
/// whatever a crash or a quit left of its last turn.
pub fn pending(data_dir: &Path, root: &Path) -> Result<Vec<HeldChange>, String> {
    let root = root.canonicalize().map_err(crate::util::err)?;
    let _one = lifecycle();
    recover(data_dir, &root)?;
    Ok(read_held(data_dir, &root))
}

/// Start guarding `root` for a turn: remember each bibliography's content.
/// A turn already guarded stays as it is, so a panel reporting `running`
/// again does not move the baseline.
pub fn begin(data_dir: &Path, root: &Path) -> Result<(), String> {
    let root = root.canonicalize().map_err(crate::util::err)?;
    let _one = lifecycle();
    if turns().contains_key(&root) {
        return Ok(());
    }
    recover(data_dir, &root)?;
    let baseline = scan(&root)?;
    save_journal(&journal_path(data_dir, &root), &baseline)?;
    turns().insert(root, Turn { baseline, data_dir: data_dir.to_path_buf() });
    ACTIVE.fetch_add(1, Ordering::SeqCst);
    Ok(())
}

/// End the turn: put back what the agent changed on its own, hold it for
/// review, and return everything held for `root`.
pub fn end(data_dir: &Path, root: &Path) -> Result<Vec<HeldChange>, String> {
    let root = root.canonicalize().map_err(crate::util::err)?;
    let _one = lifecycle();
    let baseline = turns().get(&root).map(|turn| turn.baseline.clone());
    if let Some(baseline) = baseline {
        // Still guarded while putting back, so a sync meanwhile keeps away.
        let finished = finish(data_dir, &root, &baseline);
        turns().remove(&root);
        ACTIVE.fetch_sub(1, Ordering::SeqCst);
        finished?;
    }
    Ok(read_held(data_dir, &root))
}

/// The writer dealt with the changes `ids`: they are no longer held.
pub fn resolve(data_dir: &Path, root: &Path, ids: &[String]) -> Result<Vec<HeldChange>, String> {
    let root = root.canonicalize().map_err(crate::util::err)?;
    let _one = lifecycle();
    let mut held = read_held(data_dir, &root);
    held.retain(|change| !ids.contains(&change.id));
    write_held(data_dir, &root, &held)?;
    Ok(held)
}

/// Whether a turn is guarding `root` now.
pub fn guarding(root: &Path) -> bool {
    ACTIVE.load(Ordering::SeqCst) != 0
        && root.canonicalize().is_ok_and(|root| turns().contains_key(&root))
}

/// Call before Lattice reads a bibliography to write it back changed (or
/// before it sends them all somewhere, with `relative` `None`): during a
/// guarded turn the agent's direct changes are put back and held first.
pub fn settle(root: &Path, relative: Option<&str>) -> Result<(), String> {
    if ACTIVE.load(Ordering::SeqCst) == 0 || relative.is_some_and(|path| !is_bibliography(path)) {
        return Ok(());
    }
    let root = root.canonicalize().map_err(crate::util::err)?;
    let _one = lifecycle();
    let turn = turns().get(&root).map(|turn| (turn.baseline.clone(), turn.data_dir.clone()));
    let Some((baseline, data_dir)) = turn else { return Ok(()) };
    match put_back(&data_dir, &root, &baseline, relative)? {
        None => Ok(()),
        Some((_, error)) => Err(format!("Could not put back {error}")),
    }
}

/// Change the baseline of the turn guarding `root`, if one is.
fn record(root: &Path, change: impl FnOnce(&Path, &mut Snapshot)) {
    if ACTIVE.load(Ordering::SeqCst) == 0 {
        return;
    }
    // A caller that did not go through `ProjectDir` holds the root as the
    // project opened it.
    let root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let mut turns = turns();
    let Some(turn) = turns.get_mut(&root) else { return };
    change(&root, &mut turn.baseline);
    let _ = save_journal(&journal_path(&turn.data_dir, &root), &turn.baseline);
}

fn under(path: &str, folder: &str) -> bool {
    path.strip_prefix(folder).is_some_and(|rest| rest.starts_with('/'))
}

/// Lattice wrote, created or removed `relative` under `root` itself, a file
/// or a folder: what is there now is the turn's baseline. Called after the
/// write succeeded.
pub fn note_write(root: &Path, relative: &str) {
    record(root, |root, baseline| {
        // Read under the lock, so two notes for one file settle in order.
        if is_bibliography(relative) {
            baseline.set(relative.to_string(), fs::read(root.join(relative)));
        }
        let inside: Vec<String> = (baseline.files.keys().chain(&baseline.unknown))
            .filter(|path| under(path, relative))
            .cloned()
            .collect();
        for path in inside {
            let read = fs::read(root.join(&path));
            baseline.set(path, read);
        }
    });
}

/// Lattice renamed `from` to `to`, a file or a folder. The baseline moves
/// with it rather than being read again, so a direct edit the agent had made
/// to a moved bibliography is still put back, where the file now is.
pub fn note_move(root: &Path, from: &str, to: &str) {
    record(root, |root, baseline| {
        let moved = |path: &str| {
            if path == from {
                Some(to.to_string())
            } else {
                under(path, from).then(|| format!("{to}{}", &path[from.len()..]))
            }
        };
        let files: Vec<_> = (baseline.files.iter())
            // A source with nothing agreed (the agent made it) takes nothing
            // away from what the destination held.
            .filter(|(_, was)| was.is_some())
            .filter_map(|(path, was)| Some((path.clone(), moved(path)?, was.clone())))
            .collect();
        for (path, new, was) in files {
            baseline.files.insert(path, None);
            if is_bibliography(&new) {
                baseline.files.insert(new, was);
            }
        }
        let unknown: Vec<_> = (baseline.unknown.iter())
            .filter_map(|path| Some((path.clone(), moved(path)?)))
            .collect();
        for (path, new) in unknown {
            baseline.unknown.remove(&path);
            baseline.unknown.insert(new);
        }
        // A file that only now became a bibliography is the writer's own.
        if !is_bibliography(from) && is_bibliography(to) && root.join(to).is_file() {
            baseline.set(to.to_string(), fs::read(root.join(to)));
        }
    });
}

#[cfg(test)]
mod tests;
