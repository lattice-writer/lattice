//! The LaTeX engine chosen for one main document, on this computer only.
//!
//! A project has one engine (`.research/project.json`); a document that needs
//! another, such as a Chinese edition of a paper, keeps its own choice here,
//! keyed by project path. The choice is local: the folder ignores itself for
//! Git, and Overleaf sync and Lattice's history never carry `.research/`.

use super::manifest::{declares_document_class, normalize_relative, read_manifest};
use super::paths::{creation_path, safe_path, NOT_FOUND};
use super::rc_consent::runs_latexmkrc;
use super::typst_root::is_typst_path;
use crate::models::ProjectManifest;
use crate::project_fs::ProjectDir;
use crate::util::err;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

const DIRECTORY: &str = ".research/document-engines";
const STORE: &str = ".research/document-engines/choices.json";

/// The latest change made to each document's choice in one project, for its
/// Undo and its rebuild. Anything that changes, moves or deletes that
/// document's choice drops or replaces its entry.
#[derive(Default)]
struct Undoable {
    changes: BTreeMap<String, Made>,
    last: u64,
}

#[derive(Clone)]
struct Made {
    change: u64,
    previous: Option<String>,
    engine: Option<String>,
}

/// What [`set_document_engine`] did.
#[derive(Debug)]
pub struct EngineChange {
    /// The choice the document had.
    pub previous: Option<String>,
    /// Names this change, for [`undo_document_engine`] and
    /// [`document_engine_change_holds`].
    pub change: u64,
}

/// One read-modify-write of the store at a time: a build notes its PDF on its
/// own thread while the writer may be choosing an engine.
/// One lock per project, never dropped: a slow disk under one project's read,
/// move or deletion holds up no other.
fn store_lock(root: &Path) -> &'static Mutex<Undoable> {
    static LOCKS: Mutex<BTreeMap<PathBuf, &'static Mutex<Undoable>>> = Mutex::new(BTreeMap::new());
    let root = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let mut locks = LOCKS.lock().unwrap_or_else(PoisonError::into_inner);
    locks.entry(root).or_insert_with(|| Box::leak(Box::default()))
}

fn locked(root: &Path) -> MutexGuard<'static, Undoable> {
    store_lock(root).lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Serialize, Deserialize, Default, Clone)]
pub(crate) struct Store {
    #[serde(default)]
    documents: BTreeMap<String, String>,
    /// Documents whose engine changed since a build last wrote their PDF, so
    /// no view shows it: nothing says which engine made it. Each with the
    /// number of its latest change, which only a build that read the store
    /// after it can release.
    #[serde(default)]
    stale: BTreeMap<String, u64>,
    #[serde(default)]
    marks: u64,
}

impl Store {
    fn mark(&mut self, document: String) {
        self.marks += 1;
        self.stale.insert(document, self.marks);
    }
}

/// A choice whose document is no longer at its path, for the writer to
/// choose again for the file it became, or forget.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct UnmatchedEngine {
    pub document: String,
    pub engine: String,
}

fn key(document: &str) -> String {
    let slashed = document.trim().replace('\\', "/");
    normalize_relative(&slashed).unwrap_or(slashed)
}

/// `document` as the disk spells it. On a volume that ignores letter case,
/// `% !TEX root = Main.tex` opens `main.tex`, and both must reach one choice.
fn on_disk(root: &Path, document: &str) -> String {
    let mut folder = root.to_path_buf();
    let mut parts = Vec::new();
    for part in key(document).split('/') {
        let names: Vec<String> = fs::read_dir(&folder)
            .map(|entries| {
                entries.flatten().filter_map(|entry| entry.file_name().into_string().ok()).collect()
            })
            .unwrap_or_default();
        let folded = part.to_lowercase();
        let spelled = names
            .iter()
            .find(|name| name.as_str() == part)
            .or_else(|| {
                // Only where the disk itself answers to this spelling.
                let answers = folder.join(part).exists();
                names.iter().find(|name| answers && name.to_lowercase() == folded)
            })
            .map_or(part, String::as_str)
            .to_string();
        folder.push(&spelled);
        parts.push(spelled);
    }
    parts.join("/")
}

fn unreadable(error: impl std::fmt::Display) -> String {
    format!("Could not read {STORE}: {error}. Fix or delete that file, then build again.")
}

fn read_store(root: &Path) -> Result<Store, String> {
    // Refuses a link, which a cloned project could point anywhere.
    let path = match safe_path(root, STORE) {
        Ok(path) => path,
        Err(error) if error == NOT_FOUND => return Ok(Store::default()),
        Err(error) => return Err(unreadable(error)),
    };
    let raw = match fs::read_to_string(path) {
        Ok(raw) => raw,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Store::default()),
        Err(error) => return Err(unreadable(error)),
    };
    // Never read as empty: the build would silently use another engine.
    serde_json::from_str(&raw).map_err(unreadable)
}

fn write_store(root: &Path, store: &Store) -> Result<(), String> {
    creation_path(root, STORE)?;
    let project = ProjectDir::open(root)?;
    let ignore = format!("{DIRECTORY}/.gitignore");
    if !root.join(&ignore).exists() {
        project.atomic_write(&ignore, b"*\n")?;
    }
    let json = serde_json::to_vec_pretty(store).map_err(err)?;
    // Atomic, so a full disk cannot cut every document's choice short.
    project.atomic_write(STORE, &json)
}

/// Whether this copy of the project has ever chosen an engine for a document.
/// Such a project's engine diagnostics ask before they change anything, and
/// change only the failing document.
pub fn uses_document_engines(root: &Path) -> bool {
    root.join(STORE).is_file()
}

/// Whether `relative` is a file spelled exactly so: a disk that ignores letter
/// case also answers for the spelling a case-only rename left behind.
fn spelled_exactly(root: &Path, relative: &str) -> bool {
    let mut folder = root.to_path_buf();
    for part in relative.split('/') {
        let listed = fs::read_dir(&folder).is_ok_and(|mut entries| {
            entries.any(|entry| entry.is_ok_and(|entry| entry.file_name().to_str() == Some(part)))
        });
        if !listed {
            return false;
        }
        folder.push(part);
    }
    folder.is_file()
}

/// The engine chosen for `document`, or `None` when it follows the project.
pub fn document_engine(root: &Path, document: &str) -> Result<Option<String>, String> {
    let _lock = locked(root);
    let store = read_store(root)?;
    if store.documents.is_empty() {
        return Ok(None);
    }
    Ok(store.documents.get(&on_disk(root, document)).cloned())
}

/// Whether the PDF of `document` predates its engine, and so is not its
/// result until a build with that engine writes it again.
pub fn pdf_awaits_rebuild(root: &Path, document: &str) -> bool {
    let _lock = locked(root);
    held(root, document)
}

fn held(root: &Path, document: &str) -> bool {
    read_store(root).map_or(true, |store| {
        !store.stale.is_empty() && store.stale.contains_key(&on_disk(root, document))
    })
}

/// `read` of the PDF of `document`, or `None` while it is held back. No choice
/// is made or released meanwhile, so bytes from before a change cannot pass as
/// the rebuilt ones.
pub(crate) fn read_released<T>(root: &Path, document: &str, read: impl FnOnce() -> T) -> Option<T> {
    let _lock = locked(root);
    (!held(root, document)).then(read)
}

/// The change holding back the PDF of `document`. A build takes this before it
/// reads the engine, and releases nothing newer.
pub(crate) fn rebuild_ticket(root: &Path, document: &str) -> Option<u64> {
    let _lock = locked(root);
    read_store(root).ok()?.stale.get(&on_disk(root, document)).copied()
}

/// A build holding `ticket` has published the PDF it wrote of `document`.
pub(crate) fn pdf_rebuilt(root: &Path, document: &str, ticket: Option<u64>) -> Result<(), String> {
    let Some(ticket) = ticket else { return Ok(()) };
    let _lock = locked(root);
    let mut store = read_store(root)?;
    let document = on_disk(root, document);
    if store.stale.get(&document) == Some(&ticket) {
        store.stale.remove(&document);
        write_store(root, &store)?;
    }
    Ok(())
}

/// `manifest` as a build of `document` reads it: with that document's engine.
/// Never to be written back.
pub(crate) fn manifest_for(
    root: &Path, mut manifest: ProjectManifest, document: &str,
) -> Result<ProjectManifest, String> {
    if let Some(engine) = document_engine(root, document)? {
        manifest.engine = engine;
    }
    Ok(manifest)
}

/// [`manifest_for`] of the manifest on disk.
pub fn read_manifest_for(root: &Path, document: &str) -> Result<ProjectManifest, String> {
    manifest_for(root, read_manifest(root)?, document)
}

/// Whether `document` can be built as its own root by latexmk, and so can
/// have an engine of its own.
pub(crate) fn takes_own_engine(root: &Path, document: &str) -> bool {
    !is_typst_path(document)
        && document.to_ascii_lowercase().ends_with(".tex")
        && safe_path(root, document)
            .ok()
            .and_then(|path| fs::read_to_string(path).ok())
            .is_some_and(|content| declares_document_class(&content))
}

/// Choose `engine` for `document`, or follow the project again with `None`.
pub fn set_document_engine(
    root: &Path, document: &str, engine: Option<&str>,
) -> Result<EngineChange, String> {
    let mut undoable = locked(root);
    let document = on_disk(root, document);
    set_locked(&mut undoable, root, document, engine)
}

fn set_locked(
    undoable: &mut Undoable, root: &Path, document: String, engine: Option<&str>,
) -> Result<EngineChange, String> {
    if engine.is_some_and(|engine| !matches!(engine, "pdf" | "xelatex" | "lualatex")) {
        return Err("Choose pdf, xelatex, or lualatex.".to_string());
    }
    if engine.is_some() && !takes_own_engine(root, &document) {
        return Err(format!(
            "{document} has no \\documentclass of its own, so it builds with its main document's engine."
        ));
    }
    let mut store = read_store(root)?;
    let previous = store.documents.get(&document).cloned();
    // Choosing what already applies writes nothing: a store that exists
    // changes how this project's engine diagnostics are answered.
    let unchanged = previous.as_deref() == engine;
    if !unchanged {
        match engine {
            Some(engine) => store.documents.insert(document.clone(), engine.to_string()),
            None => store.documents.remove(&document),
        };
        store.mark(document.clone());
        write_store(root, &store)?;
    }
    let wanted = engine.map(str::to_string);
    // Choosing the same again keeps the change a waiting rebuild was asked by.
    let standing =
        undoable.changes.get(&document).filter(|made| unchanged && made.engine == wanted);
    let change = match standing {
        Some(made) => made.change,
        None => {
            undoable.last += 1;
            let change = undoable.last;
            let made = Made { change, previous: previous.clone(), engine: wanted };
            undoable.changes.insert(document, made);
            change
        }
    };
    Ok(EngineChange { previous, change })
}

/// The change `change` made to `document`, while it still stands: nothing was
/// chosen for that document since, and the app neither moved nor deleted it.
fn standing(undoable: &Undoable, root: &Path, document: &str, change: u64) -> Option<Made> {
    let made = undoable.changes.get(document)?;
    let store = read_store(root).ok()?;
    let holds = made.change == change
        && store.documents.get(document) == made.engine.as_ref()
        && safe_path(root, document).is_ok_and(|path| path.is_file());
    holds.then(|| made.clone())
}

/// Whether a rebuild asked by `change` is still of the document and choice it
/// was asked for.
pub fn document_engine_change_holds(root: &Path, document: &str, change: u64) -> bool {
    engine_of_change(root, document, change).is_some()
}

/// The engine `change` left `document` with (`None`: the project's), read
/// with the check that the change still stands, so no newer choice can slip in
/// between.
pub(crate) fn engine_of_change(root: &Path, document: &str, change: u64) -> Option<Option<String>> {
    let undoable = locked(root);
    let document = on_disk(root, document);
    standing(&undoable, root, &document, change).map(|made| made.engine)
}

/// Take back the change `change` named, unless the document has been chosen
/// for again, renamed or deleted since: a new file at its path, or a newer
/// choice, is not this one's to overwrite. Returns the change that names the
/// restored choice, for its rebuild.
pub fn undo_document_engine(root: &Path, document: &str, change: u64) -> Result<u64, String> {
    let mut undoable = locked(root);
    let document = on_disk(root, document);
    let Some(made) = standing(&undoable, root, &document, change) else {
        return Err(format!("{document} has changed since, so its engine was left as it is."));
    };
    set_locked(&mut undoable, root, document, made.previous.as_deref()).map(|undone| undone.change)
}

/// The choices whose document is no longer where it was.
pub fn unmatched_document_engines(root: &Path) -> Result<Vec<UnmatchedEngine>, String> {
    let _lock = locked(root);
    Ok((read_store(root)?.documents.into_iter())
        .filter(|(path, _)| !spelled_exactly(root, path))
        .map(|(document, engine)| UnmatchedEngine { document, engine })
        .collect())
}

/// Forget the unmatched choice offered for `from`, and only that: a file back
/// at the path keeps it.
pub fn forget_unmatched_document_engine(root: &Path, from: &str) -> Result<(), String> {
    let from = key(from);
    let _lock = locked(root);
    let mut store = read_store(root)?;
    if spelled_exactly(root, &from) || store.documents.remove(&from).is_none() {
        return Ok(());
    }
    write_store(root, &store)
}

/// Whether `path` is `folder` or something inside it, and what follows.
fn inside<'a>(path: &'a str, folder: &str) -> Option<&'a str> {
    let rest = path.strip_prefix(folder)?;
    (rest.is_empty() || rest.starts_with('/')).then_some(rest)
}

/// A move or deletion under way. It keeps the store locked until the file
/// operation is settled, so no choice can be made between the two.
pub(crate) struct Relocation {
    undoable: MutexGuard<'static, Undoable>,
    root: PathBuf,
    from: String,
    to: Option<String>,
    before: Store,
    wrote: bool,
}

impl Relocation {
    fn reaches(&self, path: &str) -> bool {
        inside(path, &self.from).is_some()
            || self.to.as_deref().is_some_and(|to| inside(path, to).is_some())
    }

    /// The file moved or went: a file made at either path later is not the one
    /// an Undo was offered for.
    pub(crate) fn commit(mut self) {
        let mut changes = std::mem::take(&mut self.undoable.changes);
        changes.retain(|path, _| !self.reaches(path));
        self.undoable.changes = changes;
    }

    /// The move or deletion failed. Part of a folder can be deleted before the
    /// rest fails, and those files stay forgotten. `stranded` says the move
    /// happened and could not be undone. What is at the destination cannot
    /// tell: a move refused over a file already there leaves one too.
    pub(crate) fn rollback(mut self, stranded: bool) {
        let left_at = |path: &str| {
            let to = self.to.as_deref().filter(|_| stranded)?;
            let at = format!("{to}{}", inside(path, &self.from)?);
            spelled_exactly(&self.root, &at).then_some(at)
        };
        let gone = |path: &str| {
            inside(path, &self.from).is_some()
                && (left_at(path).is_some() || !self.root.join(path).is_file())
        };
        let mut store = self.before.clone();
        store.documents.retain(|path, _| !gone(path));
        let known = self.before.documents.keys().chain(self.before.stale.keys());
        for path in known.collect::<BTreeSet<_>>() {
            let Some(at) = left_at(path) else { continue };
            if let Some(engine) = self.before.documents.get(path) {
                store.documents.insert(at.clone(), engine.clone());
            }
            store.mark(at);
        }
        self.undoable.changes.retain(|path, _| !gone(path));
        if self.wrote {
            if let Err(error) = write_store(&self.root, &store) {
                log::warn!("could not put the engine choices back: {error}");
            }
        }
    }
}

/// Carry the choices of `from`, a file or a folder about to move to `to`, or
/// forget them when it is about to be deleted (`None`), with what holds their
/// PDFs back. Made before the file changes, so a store that cannot be written
/// stops that too.
pub(crate) fn move_document_engines(
    root: &Path, from: &str, to: Option<&str>,
) -> Result<Relocation, String> {
    let undoable = locked(root);
    let before = read_store(root)?;
    let (root, from, to) = (root.to_path_buf(), key(from), to.map(key));
    let mut moved = Relocation { undoable, root, from, to, before, wrote: false };
    let mut store = moved.before.clone();
    store.documents.retain(|path, _| !moved.reaches(path));
    let known = moved.before.documents.keys().chain(moved.before.stale.keys());
    for path in known.filter(|path| moved.reaches(path)).collect::<BTreeSet<_>>() {
        store.mark(path.clone());
        if let (Some(rest), Some(to)) = (inside(path, &moved.from), &moved.to) {
            store.mark(format!("{to}{rest}"));
            if let Some(engine) = moved.before.documents.get(path) {
                store.documents.insert(format!("{to}{rest}"), engine.clone());
            }
        }
    }
    if store.marks != moved.before.marks {
        write_store(&moved.root, &store)?;
        moved.wrote = true;
    }
    Ok(moved)
}

/// How one document that can have its own engine is set.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct DocumentEngineEntry {
    pub document: String,
    /// Its own engine; `None` follows the project.
    pub choice: Option<String>,
}

/// What the engine menu shows.
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct DocumentEngineState {
    /// The document Build compiles now.
    pub target: DocumentEngineEntry,
    /// The open file, when it is another document of its own, which only
    /// Build current document compiles.
    pub current: Option<DocumentEngineEntry>,
    pub project_engine: String,
    /// The project has an rc file, whose own engine outranks these choices.
    pub latexmkrc: bool,
    pub unmatched: Vec<UnmatchedEngine>,
}

pub(crate) fn engine_state(
    root: &Path, target: String, open: Option<&str>,
) -> Result<DocumentEngineState, String> {
    let entry = |document: String| -> Result<DocumentEngineEntry, String> {
        Ok(DocumentEngineEntry { choice: document_engine(root, &document)?, document })
    };
    let target = on_disk(root, &target);
    let current = open
        .map(|open| on_disk(root, open))
        .filter(|open| *open != target && takes_own_engine(root, open))
        .map(entry)
        .transpose()?;
    Ok(DocumentEngineState {
        target: entry(target)?,
        current,
        project_engine: read_manifest(root)?.engine,
        latexmkrc: runs_latexmkrc(root),
        unmatched: unmatched_document_engines(root)?,
    })
}

#[cfg(test)]
mod tests;
