//! The LaTeX engine chosen for one main document, on this computer only.
//!
//! A project has one engine (`.research/project.json`); a document that needs
//! another, such as a Chinese edition of a paper, keeps its own choice here,
//! keyed by project path. The choice is local: the folder ignores itself for
//! Git, and Overleaf sync and Lattice's history never carry `.research/`.

use super::manifest::{
    declares_document_class, has_latexmkrc, normalize_relative, read_manifest, write_pretty_json,
};
use super::paths::safe_path;
use super::tree::file_identity;
use super::typst_root::is_typst_path;
use crate::models::ProjectManifest;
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

#[derive(Serialize, Deserialize, Default, Clone, PartialEq, Eq)]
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

fn read_store(root: &Path) -> Result<Store, String> {
    let raw = match fs::read_to_string(root.join(STORE)) {
        Ok(raw) => raw,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Store::default()),
        Err(error) => return Err(format!("Could not read {STORE}: {error}")),
    };
    // Never read as empty: the build would silently use another engine.
    serde_json::from_str(&raw).map_err(|error| format!("Could not read {STORE}: {error}"))
}

fn write_store(root: &Path, store: &Store) -> Result<(), String> {
    // `safe_path` refuses a symlinked `.research`, which a cloned project
    // could use to send this write outside the folder.
    super::paths::creation_path(root, STORE)?;
    fs::create_dir_all(root.join(DIRECTORY)).map_err(err)?;
    let ignore = root.join(DIRECTORY).join(".gitignore");
    if !ignore.exists() {
        fs::write(ignore, "*\n").map_err(err)?;
    }
    write_pretty_json(&root.join(STORE), store)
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
    let Some((file_id, digest)) = observed(root, document) else { return false };
    if file_id.is_empty() {
        return false;
    }
    let mut matches = store.documents.iter().filter(|(path, choice)| {
        choice.file_id == file_id && choice.digest == digest && !spelled_exactly(root, path)
    });
    let (Some((from, _)), None) = (matches.next(), matches.next()) else { return false };
    let from = from.clone();
    match store.documents.remove(&from) {
        Some(choice) => store.documents.insert(document.to_string(), choice).is_none(),
        None => false,
    }
}

/// The engine chosen for `document`, or `None` when it follows the project.
pub fn document_engine(root: &Path, document: &str) -> Result<Option<String>, String> {
    let document = key(document);
    let _lock = locked();
    let mut store = read_store(root)?;
    if follow_rename(root, &mut store, &document) {
        write_store(root, &store)?;
    }
    Ok(store.documents.get(&document).map(|choice| choice.engine.clone()))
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
    let document = key(document);
    let _lock = locked();
    let Ok(mut store) = read_store(root) else { return };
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
/// Returns the choice it had, so the change can be undone.
pub fn set_document_engine(
    root: &Path, document: &str, engine: Option<&str>,
) -> Result<Option<String>, String> {
    let document = key(document);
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
    follow_rename(root, &mut store, &document);
    let previous = match engine {
        Some(engine) => {
            let (file_id, digest) = observed(root, &document).unwrap_or_default();
            let choice = Choice { engine: engine.to_string(), file_id, digest };
            store.documents.insert(document, choice)
        }
        None => store.documents.remove(&document),
    };
    write_store(root, &store)?;
    Ok(previous.map(|choice| choice.engine))
}

/// The choices whose document is no longer where it was.
pub fn unmatched_document_engines(root: &Path) -> Result<Vec<UnmatchedEngine>, String> {
    let _lock = locked();
    Ok(read_store(root)?
        .documents
        .into_iter()
        .filter(|(path, _)| !spelled_exactly(root, path))
        .map(|(document, choice)| UnmatchedEngine { document, engine: choice.engine })
        .collect())
}

/// Give the unmatched choice of `from` to the document `to`.
pub fn relink_document_engine(root: &Path, from: &str, to: &str) -> Result<(), String> {
    let (from, to) = (key(from), key(to));
    if !takes_own_engine(root, &to) {
        return Err(format!("{to} has no \\documentclass of its own."));
    }
    let _lock = locked();
    let mut store = read_store(root)?;
    let Some(mut choice) = store.documents.remove(&from) else {
        return Err(format!("No engine is kept for {from}."));
    };
    (choice.file_id, choice.digest) = observed(root, &to).unwrap_or_default();
    store.documents.insert(to, choice);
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

/// What [`relocate_document_engines`] changed, to put back if the move it
/// belongs to fails.
pub(crate) struct EngineRelocation(Option<Store>);

impl EngineRelocation {
    pub(crate) fn undo(self, root: &Path) -> Result<(), String> {
        let _lock = locked();
        self.0.map_or(Ok(()), |store| write_store(root, &store))
    }
}

/// Carry the choices of `from`, a file or a folder, to `to`.
pub(crate) fn relocate_document_engines(
    root: &Path, from: &str, to: &str,
) -> Result<EngineRelocation, String> {
    let (from, to) = (key(from), key(to));
    let _lock = locked();
    let store = read_store(root)?;
    let mut moved = Store::default();
    let mut carried = Vec::new();
    for (path, choice) in &store.documents {
        match inside(path, &from) {
            Some(rest) => carried.push((format!("{to}{rest}"), choice.clone())),
            None => {
                moved.documents.insert(path.clone(), choice.clone());
            }
        }
    }
    if carried.is_empty() {
        return Ok(EngineRelocation(None));
    }
    // Last, so a moved document's choice replaces one left at its new path.
    moved.documents.extend(carried);
    write_store(root, &moved)?;
    Ok(EngineRelocation(Some(store)))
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
    let target = key(&target);
    let current = open
        .map(key)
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
