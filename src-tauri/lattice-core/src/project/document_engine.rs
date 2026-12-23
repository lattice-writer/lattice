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
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

const DIRECTORY: &str = ".research/document-engines";
const STORE: &str = ".research/document-engines/choices.json";

/// One read-modify-write of the store at a time: a build refreshes a file's
/// identity on its own thread while the writer may be choosing an engine.
static STORE_LOCK: Mutex<()> = Mutex::new(());

fn locked() -> MutexGuard<'static, ()> {
    STORE_LOCK.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Serialize, Deserialize, Default)]
struct Store {
    #[serde(default)]
    documents: BTreeMap<String, Choice>,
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
    /// Overleaf took the file from this path and no rename is proven: the
    /// choice is only offered for relinking, so a new file here starts on the
    /// project's engine.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    detached: bool,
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
    let choice = store.documents.get(document).filter(|choice| !choice.detached)?;
    Some(choice.engine.clone())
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
        .filter(|(path, choice)| {
            !choice.detached && !choice.file_id.is_empty() && !spelled_exactly(root, path)
        })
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
    let Some(choice) = store.documents.get_mut(&document).filter(|choice| !choice.detached) else {
        return;
    };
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
/// Returns the choice it had, so the change can be undone.
pub fn set_document_engine(
    root: &Path, document: &str, engine: Option<&str>,
) -> Result<Option<String>, String> {
    let document = on_disk(root, document);
    if engine.is_some_and(|engine| !matches!(engine, "pdf" | "xelatex" | "lualatex")) {
        return Err("Choose pdf, xelatex, or lualatex.".to_string());
    }
    if engine.is_some() && !takes_own_engine(root, &document) {
        return Err(format!(
            "{document} has no \\documentclass of its own, so it builds with its main document's engine."
        ));
    }
    let _lock = locked();
    let mut store = read_store(root)?;
    let followed = follow_rename(root, &mut store, &document);
    let previous = applied(&store, &document);
    // Choosing what already applies writes nothing: a store that exists
    // changes how this project's engine diagnostics and old PDFs are treated.
    if previous.as_deref() == engine {
        if followed {
            write_store(root, &store)?;
        }
        return Ok(previous);
    }
    match engine {
        Some(engine) => {
            let (file_id, digest) = observed(root, &document).unwrap_or_default();
            let choice = Choice { engine: engine.to_string(), file_id, digest, detached: false };
            store.documents.insert(document, choice);
        }
        None => {
            store.documents.remove(&document);
        }
    }
    write_store(root, &store)?;
    Ok(previous)
}

/// The choices whose document is no longer where it was.
pub fn unmatched_document_engines(root: &Path) -> Result<Vec<UnmatchedEngine>, String> {
    let _lock = locked();
    Ok(read_store(root)?
        .documents
        .into_iter()
        .filter(|(path, choice)| choice.detached || !spelled_exactly(root, path))
        .map(|(document, choice)| UnmatchedEngine { document, engine: choice.engine })
        .collect())
}

/// Give the unmatched choice of `from` to the document `to`, which must have
/// none: a relink never overwrites one.
pub fn relink_document_engine(root: &Path, from: &str, to: &str) -> Result<(), String> {
    let (from, to) = (key(from), on_disk(root, to));
    if !takes_own_engine(root, &to) {
        return Err(format!("{to} has no \\documentclass of its own."));
    }
    let _lock = locked();
    let mut store = read_store(root)?;
    let Some(choice) = store.documents.get(&from) else {
        return Err(format!("No engine is kept for {from}."));
    };
    // The menu that offered this may be older than the file coming back.
    if !choice.detached && spelled_exactly(root, &from) {
        return Err(format!("{from} is back, so its engine stays with it."));
    }
    if from != to && store.documents.contains_key(&to) {
        return Err(format!(
            "{to} already has an engine of its own. Set it to follow the project first."
        ));
    }
    let Some(mut choice) = store.documents.remove(&from) else { return Ok(()) };
    (choice.file_id, choice.digest) = observed(root, &to).unwrap_or_default();
    choice.detached = false;
    store.documents.insert(to, choice);
    write_store(root, &store)
}

/// Stop applying the choice of `document` and offer it for relinking instead.
pub(crate) fn detach_document_engine(root: &Path, document: &str) -> Result<(), String> {
    let document = key(document);
    let _lock = locked();
    let mut store = read_store(root)?;
    let Some(choice) = store.documents.get_mut(&document) else { return Ok(()) };
    choice.detached = true;
    write_store(root, &store)
}

/// Whether `path` is `folder` or something inside it, and what follows.
fn inside<'a>(path: &'a str, folder: &str) -> Option<&'a str> {
    let rest = path.strip_prefix(folder)?;
    (rest.is_empty() || rest.starts_with('/')).then_some(rest)
}

/// Forget the choices of `path` and everything inside it, as deleting it does.
pub fn forget_document_engines(root: &Path, path: &str) -> Result<(), String> {
    let path = key(path);
    let _lock = locked();
    let mut store = read_store(root)?;
    let before = store.documents.len();
    store.documents.retain(|document, _| inside(document, &path).is_none());
    if store.documents.len() == before {
        return Ok(());
    }
    write_store(root, &store)
}

/// The choices [`relocate_document_engines`] moved, to put back if the move
/// they belong to fails. Only those: others may have changed since.
pub(crate) struct EngineRelocation(Vec<Relocated>);

struct Relocated {
    from: String,
    to: String,
    choice: Choice,
    /// What was kept at `to` before.
    displaced: Option<Choice>,
}

impl EngineRelocation {
    pub(crate) fn undo(self, root: &Path) -> Result<(), String> {
        if self.0.is_empty() {
            return Ok(());
        }
        let _lock = locked();
        let mut store = read_store(root)?;
        for moved in self.0 {
            if store.documents.get(&moved.to) == Some(&moved.choice) {
                store.documents.remove(&moved.to);
                if let Some(displaced) = moved.displaced {
                    store.documents.insert(moved.to, displaced);
                }
            }
            store.documents.entry(moved.from).or_insert(moved.choice);
        }
        write_store(root, &store)
    }
}

/// Carry the choices of `from`, a file or a folder, to `to`.
pub(crate) fn relocate_document_engines(
    root: &Path, from: &str, to: &str,
) -> Result<EngineRelocation, String> {
    let (from, to) = (key(from), key(to));
    let _lock = locked();
    let mut store = read_store(root)?;
    let carried: Vec<(String, String)> = store
        .documents
        .keys()
        .filter_map(|path| inside(path, &from).map(|rest| (path.clone(), format!("{to}{rest}"))))
        .collect();
    if carried.is_empty() {
        return Ok(EngineRelocation(Vec::new()));
    }
    let mut moved = Vec::new();
    for (from, to) in carried {
        let Some(choice) = store.documents.remove(&from) else { continue };
        let displaced = store.documents.insert(to.clone(), choice.clone());
        moved.push(Relocated { from, to, choice, displaced });
    }
    write_store(root, &store)?;
    Ok(EngineRelocation(moved))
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
