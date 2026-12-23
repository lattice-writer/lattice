//! The LaTeX engine chosen for one main document, on this computer only.
//!
//! A project has one engine (`.research/project.json`); a document that needs
//! another, such as a Chinese edition of a paper, keeps its own choice here,
//! keyed by project path. The choice is local: the folder ignores itself for
//! Git, and Overleaf sync and Lattice's history never carry `.research/`.

use super::manifest::{declares_document_class, has_latexmkrc, normalize_relative, read_manifest};
use super::paths::{creation_path, safe_path, NOT_FOUND};
use super::tree::file_identity;
use super::typst_root::is_typst_path;
use crate::models::ProjectManifest;
use crate::project_fs::ProjectDir;
use crate::util::{err, sha256_hex};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

const DIRECTORY: &str = ".research/document-engines";
const STORE: &str = ".research/document-engines/choices.json";

/// The latest change made to each document's choice, by project and document,
/// for its Undo and its rebuild. Anything that changes, moves or deletes that
/// document's choice drops or replaces its entry.
struct Undoable {
    changes: BTreeMap<(PathBuf, String), Made>,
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

/// One read-modify-write of the store at a time: a build refreshes a file's
/// identity on its own thread while the writer may be choosing an engine.
static STORE_LOCK: Mutex<Undoable> = Mutex::new(Undoable { changes: BTreeMap::new(), last: 0 });

fn locked() -> MutexGuard<'static, Undoable> {
    STORE_LOCK.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Serialize, Deserialize, Default, Clone, PartialEq, Eq)]
struct Store {
    #[serde(default)]
    documents: BTreeMap<String, Choice>,
    /// Choices whose file Overleaf or a move took from the path, by that path
    /// and only offered for relinking: a new file there starts on the
    /// project's engine.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    detached: BTreeMap<String, String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct Choice {
    engine: String,
    /// The file this was chosen for as last seen: what a rename made outside
    /// Lattice keeps, and so what it is followed by.
    #[serde(default)]
    file_id: String,
    #[serde(default)]
    digest: String,
    /// Where Overleaf's history showed this file renamed, in a sync that left
    /// the old copy here: the next sync can no longer read that history.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    renamed_to: String,
}

/// A choice whose document is no longer at its path, for the writer to move
/// to another document or forget.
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

/// The engine that applies at `document`.
fn applied(store: &Store, document: &str) -> Option<String> {
    store.documents.get(document).map(|choice| choice.engine.clone())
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

fn observed(root: &Path, document: &str) -> Option<(String, String)> {
    let path = safe_path(root, document).ok()?;
    let digest = sha256_hex(fs::read(&path).ok()?);
    Some((file_identity(&path), digest))
}

/// Move to `document` the choice of a file renamed outside Lattice: one whose
/// path is gone and which is, by identity and content both, this very file.
/// Anything less certain stays where it is and is reported as unmatched.
fn follow_rename(root: &Path, store: &mut Store, document: &str) -> bool {
    if store.documents.contains_key(document) {
        return false;
    }
    let gone: Vec<(&String, &Choice)> = store
        .documents
        .iter()
        .filter(|(path, choice)| !choice.file_id.is_empty() && !spelled_exactly(root, path))
        .collect();
    // Asked at every menu draw and build: read the file only for a candidate.
    if gone.is_empty() {
        return false;
    }
    let Some((file_id, digest)) = observed(root, document) else { return false };
    let mut matches =
        gone.into_iter().filter(|(_, choice)| choice.file_id == file_id && choice.digest == digest);
    let (Some((from, _)), None) = (matches.next(), matches.next()) else { return false };
    let from = from.clone();
    match store.documents.remove(&from) {
        Some(choice) => store.documents.insert(document.to_string(), choice).is_none(),
        None => false,
    }
}

/// The engine chosen for `document`, or `None` when it follows the project.
pub fn document_engine(root: &Path, document: &str) -> Result<Option<String>, String> {
    let _lock = locked();
    let mut store = read_store(root)?;
    if store.documents.is_empty() {
        return Ok(None);
    }
    let document = on_disk(root, document);
    if follow_rename(root, &mut store, &document) {
        write_store(root, &store)?;
    }
    Ok(applied(&store, &document))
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

/// Note the file a chosen engine's document is now, as each build of it does:
/// a save replaces the file, and a later rename is matched against this one.
pub(crate) fn remember_document_file(root: &Path, document: &str) {
    let _lock = locked();
    let Ok(mut store) = read_store(root) else { return };
    if store.documents.is_empty() {
        return;
    }
    let document = on_disk(root, document);
    let Some(choice) = store.documents.get_mut(&document) else { return };
    let Some((file_id, digest)) = observed(root, &document) else { return };
    if choice.file_id == file_id && choice.digest == digest {
        return;
    }
    (choice.file_id, choice.digest) = (file_id, digest);
    if let Err(error) = write_store(root, &store) {
        log::warn!("could not note {document} for its engine: {error}");
    }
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
    let document = on_disk(root, document);
    set_locked(&mut locked(), root, document, engine)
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
    let followed = follow_rename(root, &mut store, &document);
    let previous = applied(&store, &document);
    // Choosing what already applies writes nothing: a store that exists
    // changes how this project's engine diagnostics and old PDFs are treated.
    let unchanged = previous.as_deref() == engine;
    if !unchanged {
        match engine {
            Some(engine) => {
                let (file_id, digest) = observed(root, &document).unwrap_or_default();
                let engine = engine.to_string();
                let choice = Choice { engine, file_id, digest, renamed_to: String::new() };
                store.documents.insert(document.clone(), choice);
            }
            None => {
                store.documents.remove(&document);
            }
        }
    }
    if followed || !unchanged {
        write_store(root, &store)?;
    }
    let wanted = engine.map(str::to_string);
    let key = (root.to_path_buf(), document);
    // Choosing the same again keeps the change a waiting rebuild was asked by.
    let standing = undoable.changes.get(&key).filter(|made| unchanged && made.engine == wanted);
    let change = match standing {
        Some(made) => made.change,
        None => {
            undoable.last += 1;
            let change = undoable.last;
            let made = Made { change, previous: previous.clone(), engine: wanted };
            undoable.changes.insert(key, made);
            change
        }
    };
    Ok(EngineChange { previous, change })
}

/// The change `change` made to `document`, while it still stands: nothing was
/// chosen for that document since, and the app neither moved nor deleted it.
fn standing(undoable: &Undoable, root: &Path, document: &str, change: u64) -> Option<Made> {
    let made = undoable.changes.get(&(root.to_path_buf(), document.to_string()))?;
    let store = read_store(root).ok()?;
    let holds = made.change == change
        && applied(&store, document) == made.engine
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
    let document = on_disk(root, document);
    standing(&locked(), root, &document, change).map(|made| made.engine)
}

/// Take back the change `change` named, unless the document has been chosen
/// for again, renamed or deleted since: a new file at its path, or a newer
/// choice, is not this one's to overwrite. Returns the change that names the
/// restored choice, for its rebuild.
pub fn undo_document_engine(root: &Path, document: &str, change: u64) -> Result<u64, String> {
    let document = on_disk(root, document);
    let mut undoable = locked();
    let Some(made) = standing(&undoable, root, &document, change) else {
        return Err(format!("{document} has changed since, so its engine was left as it is."));
    };
    set_locked(&mut undoable, root, document, made.previous.as_deref()).map(|undone| undone.change)
}

/// Note on the choice of `document` that the file is now `to`, for a sync that
/// could not move it yet.
pub(crate) fn note_document_rename(root: &Path, document: &str, to: &str) -> Result<(), String> {
    let _lock = locked();
    let mut store = read_store(root)?;
    let Some(choice) = store.documents.get_mut(&key(document)) else { return Ok(()) };
    choice.renamed_to = key(to);
    write_store(root, &store)
}

/// The rename [`note_document_rename`] kept for `document`.
pub(crate) fn noted_document_rename(root: &Path, document: &str) -> Option<String> {
    let _lock = locked();
    let choice = read_store(root).ok()?.documents.remove(&key(document))?;
    Some(choice.renamed_to).filter(|to| !to.is_empty())
}

/// Every rename [`note_document_rename`] has kept, by document and new path.
pub(crate) fn noted_document_renames(root: &Path) -> Result<Vec<(String, String)>, String> {
    let _lock = locked();
    Ok((read_store(root)?.documents.into_iter())
        .filter(|(_, choice)| !choice.renamed_to.is_empty())
        .map(|(document, choice)| (document, choice.renamed_to))
        .collect())
}

/// Drop each noted rename in `stale`, unless the note has changed since it was
/// read.
pub(crate) fn drop_document_renames(root: &Path, stale: &[(String, String)]) -> Result<(), String> {
    let _lock = locked();
    let mut store = read_store(root)?;
    let mut dropped = false;
    for (document, to) in stale {
        if let Some(choice) = store.documents.get_mut(document).filter(|c| c.renamed_to == *to) {
            choice.renamed_to.clear();
            dropped = true;
        }
    }
    if dropped {
        write_store(root, &store)?;
    }
    Ok(())
}

/// The choices whose document is no longer where it was.
pub fn unmatched_document_engines(root: &Path) -> Result<Vec<UnmatchedEngine>, String> {
    let _lock = locked();
    let store = read_store(root)?;
    let gone = (store.documents.into_iter())
        .filter(|(path, _)| !spelled_exactly(root, path))
        .map(|(path, choice)| (path, choice.engine));
    Ok((store.detached.into_iter().chain(gone))
        .map(|(document, engine)| UnmatchedEngine { document, engine })
        .collect())
}

/// Give the unmatched choice of `from` to the document `to`, which must have
/// none: a relink never overwrites one.
pub fn relink_document_engine(root: &Path, from: &str, to: &str) -> Result<(), String> {
    let (from, to) = (key(from), on_disk(root, to));
    if !takes_own_engine(root, &to) {
        return Err(format!("{to} has no \\documentclass of its own."));
    }
    let mut undoable = locked();
    let mut store = read_store(root)?;
    let detached = store.detached.get(&from).cloned();
    // The menu that offered this may be older than the file coming back.
    if detached.is_none() && !store.documents.contains_key(&from) {
        return Err(format!("No engine is kept for {from}."));
    }
    if detached.is_none() && spelled_exactly(root, &from) {
        return Err(format!("{from} is back, so its engine stays with it."));
    }
    if (from != to || detached.is_some()) && store.documents.contains_key(&to) {
        return Err(format!(
            "{to} already has an engine of its own. Set it to follow the project first."
        ));
    }
    let engine = match detached {
        Some(engine) => store.detached.remove(&from).unwrap_or(engine),
        None => match store.documents.remove(&from) {
            Some(choice) => choice.engine,
            None => return Ok(()),
        },
    };
    let (file_id, digest) = observed(root, &to).unwrap_or_default();
    undoable.changes.remove(&(root.to_path_buf(), to.clone()));
    store.documents.insert(to, Choice { engine, file_id, digest, renamed_to: String::new() });
    write_store(root, &store)
}

/// Forget the unmatched choice offered for `from`, and only that: a file now
/// at the path keeps its own.
pub fn forget_unmatched_document_engine(root: &Path, from: &str) -> Result<(), String> {
    let from = key(from);
    let _lock = locked();
    let mut store = read_store(root)?;
    let kept = store.detached.remove(&from).is_none();
    if kept && (spelled_exactly(root, &from) || store.documents.remove(&from).is_none()) {
        return Ok(());
    }
    write_store(root, &store)
}

/// Drop each noted rename to `path` or into it: the copy it named is about to
/// move or go, and a file made there later is not that copy.
fn void_renames_to(store: &mut Store, path: &str) {
    for choice in store.documents.values_mut() {
        if inside(&choice.renamed_to, path).is_some() {
            choice.renamed_to.clear();
        }
    }
}

/// Whether `path` is `folder` or something inside it, and what follows.
fn inside<'a>(path: &'a str, folder: &str) -> Option<&'a str> {
    let rest = path.strip_prefix(folder)?;
    (rest.is_empty() || rest.starts_with('/')).then_some(rest)
}

/// The store held still while a file and its choice change together: no build
/// or menu reads or writes it meanwhile. `commit` once the file changed, or
/// `restore` when that failed.
pub(crate) struct EngineHold {
    root: PathBuf,
    before: Store,
    after: Option<Store>,
    /// The documents with a choice whose file was at its path.
    present: BTreeSet<String>,
    /// The paths whose earlier changes no longer stand once this one does.
    stale: Vec<String>,
    undoable: MutexGuard<'static, Undoable>,
}

/// Hold the store for a move or a deletion about to happen. Every change to it
/// is made before the file's, so a store that cannot be written stops that too.
pub(crate) fn hold_document_engines(root: &Path) -> Result<EngineHold, String> {
    let undoable = locked();
    let before = read_store(root)?;
    let present =
        before.documents.keys().filter(|path| spelled_exactly(root, path)).cloned().collect();
    Ok(EngineHold {
        root: root.to_path_buf(),
        before,
        after: None,
        present,
        stale: Vec::new(),
        undoable,
    })
}

impl EngineHold {
    fn save(&mut self, store: Store) -> Result<(), String> {
        if store != self.before {
            write_store(&self.root, &store)?;
            self.after = Some(store);
        }
        Ok(())
    }

    fn drop_undo(&mut self, path: &str) {
        let root = &self.root;
        self.undoable
            .changes
            .retain(|(project, document), _| project != root || inside(document, path).is_none());
    }

    /// The rename [`note_document_rename`] kept for `path`, as the store is
    /// held.
    pub(crate) fn noted(&self, path: &str) -> Option<String> {
        let store = self.after.as_ref().unwrap_or(&self.before);
        let to = store.documents.get(&key(path))?.renamed_to.clone();
        Some(to).filter(|to| !to.is_empty())
    }

    /// The file changed: what was asked of its old paths no longer stands.
    pub(crate) fn commit(mut self) {
        for path in std::mem::take(&mut self.stale) {
            self.drop_undo(&path);
        }
    }

    /// Carry the choices of `from`, a file or a folder, to `to`, before the
    /// move. A document already at its new path keeps its own, and a choice
    /// whose file left that path is only offered again.
    pub(crate) fn relocate(&mut self, from: &str, to: &str) -> Result<(), String> {
        let (from, to) = (key(from), key(to));
        self.stale.extend([from.clone(), to.clone()]);
        let mut store = self.before.clone();
        void_renames_to(&mut store, &from);
        void_renames_to(&mut store, &to);
        let carried: Vec<(String, String)> = (store.documents.keys())
            .filter_map(|path| {
                inside(path, &from).map(|rest| (path.clone(), format!("{to}{rest}")))
            })
            .collect();
        for (from, to) in carried {
            let Some(choice) = store.documents.remove(&from) else { continue };
            if store.documents.contains_key(&to) && spelled_exactly(&self.root, &to) {
                store.detached.insert(from, choice.engine);
            } else if let Some(left) = store.documents.insert(to.clone(), choice) {
                store.detached.insert(to, left.engine);
            }
        }
        // What is still kept inside `to` was some other file's.
        if !spelled_exactly(&self.root, &to) {
            let moved: Vec<String> = (self.before.documents.keys())
                .filter_map(|path| inside(path, &from).map(|rest| format!("{to}{rest}")))
                .collect();
            let stale: Vec<String> = (store.documents.keys())
                .filter(|path| inside(path, &to).is_some() && !moved.contains(path))
                .cloned()
                .collect();
            for path in stale {
                if let Some(choice) = store.documents.remove(&path) {
                    store.detached.insert(path, choice.engine);
                }
            }
        }
        self.save(store)
    }

    /// Stop applying the choice of `path` and offer it for relinking instead.
    pub(crate) fn detach(&mut self, path: &str) -> Result<(), String> {
        let path = key(path);
        self.stale.push(path.clone());
        let mut store = self.before.clone();
        void_renames_to(&mut store, &path);
        if let Some(choice) = store.documents.remove(&path) {
            store.detached.insert(path, choice.engine);
        }
        self.save(store)
    }

    /// Forget the choices of `path` and everything inside it, as deleting it
    /// does.
    pub(crate) fn forget(&mut self, path: &str) -> Result<(), String> {
        let path = key(path);
        self.stale.push(path.clone());
        let mut store = self.before.clone();
        void_renames_to(&mut store, &path);
        store.documents.retain(|document, _| inside(document, &path).is_none());
        self.save(store)
    }

    /// The move or deletion failed: put the choices back. A file it took from
    /// its path all the same (part of a folder deleted, a rename that could
    /// not be taken back) keeps what was done to its choice.
    pub(crate) fn restore(mut self) -> Result<(), String> {
        let (root, stale) = (&self.root, std::mem::take(&mut self.stale));
        self.undoable.changes.retain(|(project, document), _| {
            project != root
                || !stale.iter().any(|path| inside(document, path).is_some())
                || spelled_exactly(root, document)
        });
        let Some(after) = self.after.take() else { return Ok(()) };
        let gone: Vec<String> = (self.present.iter())
            .filter(|path| !spelled_exactly(&self.root, path))
            .cloned()
            .collect();
        let mut store = self.before.clone();
        if !gone.is_empty() {
            for path in &gone {
                store.documents.remove(path);
                if let Some(engine) = after.detached.get(path) {
                    store.detached.insert(path.clone(), engine.clone());
                }
            }
            for (path, choice) in after.documents {
                if !self.present.contains(&path) && spelled_exactly(&self.root, &path) {
                    store.documents.insert(path, choice);
                }
            }
        }
        // Part of a folder can go before the rest fails.
        for choice in store.documents.values_mut() {
            if !choice.renamed_to.is_empty() && !spelled_exactly(&self.root, &choice.renamed_to) {
                choice.renamed_to.clear();
            }
        }
        write_store(&self.root, &store)
    }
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
        latexmkrc: has_latexmkrc(root),
        unmatched: unmatched_document_engines(root)?,
    })
}

#[cfg(test)]
mod tests;
