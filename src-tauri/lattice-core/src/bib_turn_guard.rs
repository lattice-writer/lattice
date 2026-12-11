//! Keeps a project's bibliographies behind the writer's review while the
//! built-in agent runs without the sandbox that would refuse its `.bib`
//! writes (`synara::bibliography_guard`: Windows, Linux without bubblewrap,
//! FUSE or user namespaces, or a project in a folder the sandbox leaves open).
//!
//! The rule, per project: when a turn ends, every `.bib` holds what it held
//! when the turn began, plus what Lattice itself wrote since (the typed
//! bibliography tools and the editor, which reach disk through
//! `ProjectDir`), plus the entries the writer then accepts in review. A
//! change the agent made by any other route is put back and kept as a
//! [`HeldChange`] until the writer accepts or discards it.
//!
//! This is an after-the-fact check, not a block: during the turn a build
//! reads the agent's text, and a Lattice write that read an agent-edited
//! file first carries that edit with it as its own.
//!
//! The turn's starting contents are kept in Lattice's data folder, so a
//! turn cut short by a crash is settled at the next start rather than
//! leaving the agent's text in the file.

use crate::project_fs::ProjectDir;
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

/// Bibliographies are small; a project folder with more files than this is
/// not a writing project the agent should be loose in.
const MAX_BIBLIOGRAPHIES: usize = 2_000;
const FOLDER: &str = "agent-bib-guard";

/// One bibliography the agent changed by a route Lattice does not own, as it
/// stood before (`baseline`) and as the agent left it (`agent`). `None` is
/// no file there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HeldChange {
    pub path: String,
    pub baseline: Option<String>,
    pub agent: Option<String>,
}

/// What each bibliography held, by project-relative path; `None` is none.
type Contents = BTreeMap<String, Option<Vec<u8>>>;

struct Turn {
    baseline: Contents,
    journal: PathBuf,
}

static TURNS: Mutex<BTreeMap<PathBuf, Turn>> = Mutex::new(BTreeMap::new());
/// Lets every `ProjectDir` write skip the lock while no turn is guarded.
static ACTIVE: AtomicUsize = AtomicUsize::new(0);

fn turns() -> std::sync::MutexGuard<'static, BTreeMap<PathBuf, Turn>> {
    TURNS.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn is_bibliography(relative: &str) -> bool {
    relative.len() > 4 && relative.get(relative.len() - 4..).is_some_and(|tail| tail.eq_ignore_ascii_case(".bib"))
}

/// The project's bibliographies as they are now. Hidden folders hold
/// Lattice's own copies (Overleaf's sync base) and are not the project's.
fn scan(root: &Path) -> Result<Contents, String> {
    fn visit(root: &Path, folder: &Path, found: &mut Contents) -> Result<(), String> {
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
            } else if is_bibliography(&name) && found.len() < MAX_BIBLIOGRAPHIES {
                let relative = path
                    .strip_prefix(root)
                    .map_err(|error| error.to_string())?
                    .components()
                    .map(|part| part.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("/");
                if let Ok(bytes) = fs::read(&path) {
                    found.insert(relative, Some(bytes));
                }
            }
        }
        Ok(())
    }
    let mut found = Contents::new();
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

fn save_journal(journal: &Path, baseline: &Contents) -> Result<(), String> {
    let encoded: BTreeMap<&String, Option<String>> = baseline
        .iter()
        .map(|(path, bytes)| (path, bytes.as_ref().map(|bytes| STANDARD.encode(bytes))))
        .collect();
    write_whole(journal, &serde_json::to_vec(&encoded).map_err(|error| error.to_string())?)
}

fn load_journal(journal: &Path) -> Option<Contents> {
    let text = fs::read_to_string(journal).ok()?;
    let encoded: BTreeMap<String, Option<String>> = serde_json::from_str(&text).ok()?;
    encoded
        .into_iter()
        .map(|(path, bytes)| match bytes {
            None => Some((path, None)),
            Some(bytes) => Some((path, Some(STANDARD.decode(bytes).ok()?))),
        })
        .collect()
}

fn text(bytes: Option<&Vec<u8>>) -> Option<String> {
    bytes.map(|bytes| String::from_utf8_lossy(bytes).into_owned())
}

/// Put every bibliography that differs from `baseline` back, and report each
/// one that did.
fn restore(root: &Path, baseline: &Contents) -> Result<Vec<HeldChange>, String> {
    let now = scan(root)?;
    let project = ProjectDir::open(root)?;
    let mut held = Vec::new();
    for path in baseline.keys().chain(now.keys()).collect::<std::collections::BTreeSet<_>>() {
        let was = baseline.get(path).cloned().flatten();
        let is = now.get(path).cloned().flatten();
        if was == is {
            continue;
        }
        match &was {
            Some(bytes) => project.atomic_write(path, bytes)?,
            None => project.remove(path)?,
        }
        held.push(HeldChange { path: path.clone(), baseline: text(was.as_ref()), agent: text(is.as_ref()) });
    }
    Ok(held)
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

/// What the writer has yet to accept or discard in `root`.
pub fn pending(data_dir: &Path, root: &Path) -> Result<Vec<HeldChange>, String> {
    let root = root.canonicalize().map_err(crate::util::err)?;
    Ok(read_held(data_dir, &root))
}

/// Keep `changes`, replacing what was held for the same file: the text put
/// back is what the file held before, so an older entry's baseline stands.
fn hold(data_dir: &Path, root: &Path, changes: Vec<HeldChange>) -> Result<(), String> {
    if changes.is_empty() {
        return Ok(());
    }
    let mut held = read_held(data_dir, root);
    for change in changes {
        match held.iter_mut().find(|existing| existing.path == change.path) {
            Some(existing) => existing.agent = change.agent,
            None => held.push(change),
        }
    }
    write_held(data_dir, root, &held)
}

/// Start guarding `root` for a turn: remember each bibliography's content.
/// A turn already guarded stays as it is, so a panel reporting `running`
/// again does not move the baseline. A turn a crash left behind is settled
/// first.
pub fn begin(data_dir: &Path, root: &Path) -> Result<(), String> {
    let root = root.canonicalize().map_err(crate::util::err)?;
    if turns().contains_key(&root) {
        return Ok(());
    }
    let journal = journal_path(data_dir, &root);
    if let Some(left) = load_journal(&journal) {
        hold(data_dir, &root, restore(&root, &left)?)?;
    }
    let baseline = scan(&root)?;
    save_journal(&journal, &baseline)?;
    if turns().insert(root, Turn { baseline, journal }).is_none() {
        ACTIVE.fetch_add(1, Ordering::SeqCst);
    }
    Ok(())
}

/// End the turn: put back what the agent changed on its own, hold it for
/// review, and return everything held for `root`.
pub fn end(data_dir: &Path, root: &Path) -> Result<Vec<HeldChange>, String> {
    let root = root.canonicalize().map_err(crate::util::err)?;
    let turn = turns().remove(&root);
    if let Some(turn) = turn {
        ACTIVE.fetch_sub(1, Ordering::SeqCst);
        hold(data_dir, &root, restore(&root, &turn.baseline)?)?;
        let _ = fs::remove_file(turn.journal);
    }
    Ok(read_held(data_dir, &root))
}

/// The writer dealt with `path`: it is no longer held.
pub fn resolve(data_dir: &Path, root: &Path, path: &str) -> Result<Vec<HeldChange>, String> {
    let root = root.canonicalize().map_err(crate::util::err)?;
    let mut held = read_held(data_dir, &root);
    held.retain(|change| change.path != path);
    write_held(data_dir, &root, &held)?;
    Ok(held)
}

/// Lattice wrote, created, moved or removed `relative` under `root` itself:
/// its content now is the turn's baseline for that file. Called by every
/// `ProjectDir` mutation, and by a sync's deletion of a local file, after it succeeded.
pub fn note_write(root: &Path, relative: &str) {
    if ACTIVE.load(Ordering::SeqCst) == 0 || !is_bibliography(relative) {
        return;
    }
    // A caller that did not go through `ProjectDir` (Overleaf's deletion of a
    // file the project dropped) holds the root as the project opened it.
    let root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let mut turns = turns();
    let Some(turn) = turns.get_mut(&root) else { return };
    // The file as Lattice left it; read under the lock so two notes for one
    // file settle in the order they were taken.
    let bytes = fs::read(root.join(relative)).ok();
    turn.baseline.insert(relative.to_string(), bytes);
    let _ = save_journal(&turn.journal, &turn.baseline);
}

#[cfg(test)]
mod tests;
