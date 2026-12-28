//! What the native app tracks changes in: every file the project tree lists
//! as text, not only the paper's LaTeX and bibliography, which is all the
//! classic app tracks ([`super::is_reviewable_path`] stays its rule).
//!
//! Both apps share `.research/review/` ([`super::review_mode`]). The state
//! file says whether the bases cover every text file (`tracksText`): review
//! mode turned on by the classic app, or before this app tracked them all,
//! left the other files without one, and they are given their present text
//! rather than read as made since.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path};

use serde::Serialize;

use super::paths::{relative_to, safe_path, validate_transaction_path};
use super::review_mode::{
    is_reviewable_path, read_state, review_base_directory, review_excluded, start_review,
    stop_review, write_state, ReviewState, REVIEW_DIRECTORY,
};
use super::tree::{
    classify_file_bytes, project_tree_path_visible, scan_tree, tree_files, ContentKind, TreeView,
};
use crate::project_fs::ProjectDir;
use crate::util::err;

pub use authors::{Author, Authorship, Touch};

mod authors;

/// The largest file changes are tracked in; a bigger one is generated data.
pub const LARGEST_TRACKED_FILE: u64 = 4 * 1024 * 1024;

const BASE_DIRECTORY: &str = ".research/review/base";
const AUTHORS_DIRECTORY: &str = ".research/review/authors";
const REVIEW_OFF: &str = "Review mode is off in this project.";

/// Why a file has no tracked changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Untracked {
    TooLarge,
    NotText,
    /// A build output, a dot path, or one of Lattice's own.
    Hidden,
    Link,
}

/// Tracked changes as a project has them.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tracking {
    pub started_at: String,
    /// Turned on by the setting that marks the Agent's changes, not by the
    /// writer's Track changes: what the writer types is accepted as typed.
    pub automatic: bool,
    pub bases: BTreeMap<String, String>,
    /// Files left without a base that are not new: never tracked.
    pub excluded: BTreeSet<String>,
    /// Who wrote into each file since its base.
    #[serde(skip)]
    pub authors: BTreeMap<String, Authorship>,
}

/// What a path holds, to tracking. A file that is gone and one that may not
/// be read are told apart: only the first can be a deletion, or be written.
#[derive(Debug, PartialEq, Eq)]
pub enum Found {
    Text(String),
    Absent,
    Untracked(Untracked),
}

/// Whether `relative` is somewhere the project tree shows: no build output
/// and no dotted or app folder anywhere on the way. The file need not exist.
pub fn is_tracked_location(root: &Path, relative: &str) -> bool {
    if validate_transaction_path(relative).is_err() {
        return false;
    }
    let mut prefix = std::path::PathBuf::new();
    Path::new(relative).components().all(|component| {
        let Component::Normal(name) = component else {
            return false;
        };
        prefix.push(name);
        !name.to_string_lossy().starts_with('.') && project_tree_path_visible(root, &prefix)
    })
}

/// What `relative` holds now, read once.
pub fn find_tracked(root: &Path, relative: &str) -> Found {
    if !is_tracked_location(root, relative) {
        return Found::Untracked(Untracked::Hidden);
    }
    let path = root.join(relative);
    let metadata = match fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == ErrorKind::NotFound => return Found::Absent,
        Err(_) => return Found::Untracked(Untracked::NotText),
    };
    if metadata.file_type().is_symlink() || safe_path(root, relative).is_err() {
        return Found::Untracked(Untracked::Link);
    }
    if !metadata.is_file() {
        return Found::Untracked(Untracked::NotText);
    }
    if metadata.len() > LARGEST_TRACKED_FILE {
        return Found::Untracked(Untracked::TooLarge);
    }
    let text = fs::read(&path)
        .ok()
        .filter(|bytes| classify_file_bytes(bytes) == ContentKind::Text)
        .and_then(|bytes| String::from_utf8(bytes).ok());
    text.map_or(Found::Untracked(Untracked::NotText), Found::Text)
}

/// Why `relative` cannot be tracked, or `None` when it can (a file that is
/// not there can, so its deletion shows).
pub fn untracked_reason(root: &Path, relative: &str) -> Option<Untracked> {
    match find_tracked(root, relative) {
        Found::Untracked(reason) => Some(reason),
        _ => None,
    }
}

/// The text of `relative` as it is on disk, if it is there and trackable.
pub fn tracked_text(root: &Path, relative: &str) -> Option<String> {
    match find_tracked(root, relative) {
        Found::Text(text) => Some(text),
        _ => None,
    }
}

/// Which file on disk `relative` is, so a rename can be told from one file
/// deleted and another made. `None` where the system gives no such number.
pub fn file_identity(root: &Path, relative: &str) -> Option<(u64, u64)> {
    let metadata = fs::symlink_metadata(root.join(relative)).ok()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        Some((metadata.dev(), metadata.ino()))
    }
    #[cfg(not(unix))]
    {
        let _ = metadata;
        None
    }
}

fn breaks_normalized(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// Decide on a file no editor holds: it becomes `next` (`None`: goes to the
/// Trash) only while it still holds `expected` (`None`: is still not there),
/// so a decision never replaces what was not reviewed. Line breaks are
/// compared and kept as the file has them.
pub fn replace_tracked(
    root: &Path, path: &str, expected: Option<&str>, next: Option<&str>,
) -> Result<(), String> {
    require_on(root, path)?;
    let current = match find_tracked(root, path) {
        Found::Text(text) => Some(text),
        Found::Absent => None,
        Found::Untracked(_) => {
            return Err(format!("{path} is not a file whose changes are tracked."));
        }
    };
    if current.as_deref().map(breaks_normalized) != expected.map(breaks_normalized) {
        return Err(format!("{path} changed after it was reviewed, so it was left as it is."));
    }
    let Some(next) = next else {
        return match current {
            Some(_) => super::editor_images::to_trash(&safe_path(root, path)?),
            None => Ok(()),
        };
    };
    let crlf = current.as_deref().is_some_and(|text| {
        text.contains("\r\n") && text.matches('\n').count() == text.matches("\r\n").count()
    });
    let next = breaks_normalized(next);
    let next = if crlf { next.replace('\n', "\r\n") } else { next };
    super::history::apply_editor_transaction(root, path.to_string(), next, None, current)?;
    Ok(())
}

/// Every trackable file's text, and the other files the tree lists.
pub fn tracked_files(root: &Path) -> Result<(BTreeMap<String, String>, BTreeSet<String>), String> {
    let nodes = scan_tree(root, TreeView::Project)?;
    let mut texts = BTreeMap::new();
    let mut others = BTreeSet::new();
    for node in tree_files(&nodes) {
        let text = (node.content_kind == "text" && node.size <= LARGEST_TRACKED_FILE)
            .then(|| fs::read_to_string(root.join(&node.path)).ok())
            .flatten();
        match text {
            Some(text) => {
                texts.insert(node.path.clone(), text);
            }
            None => {
                others.insert(node.path.clone());
            }
        }
    }
    Ok((texts, others))
}

/// Refuse a private folder that a link would take outside the project.
fn contained(root: &Path) -> Result<(), String> {
    for folder in [".research", REVIEW_DIRECTORY, BASE_DIRECTORY, AUTHORS_DIRECTORY] {
        if fs::symlink_metadata(root.join(folder)).is_ok_and(|found| found.file_type().is_symlink())
        {
            return Err("Symbolic links cannot be used for project file operations.".to_string());
        }
    }
    Ok(())
}

fn write_private(root: &Path, folder: &str, path: &str, text: &str) -> Result<(), String> {
    ProjectDir::open(root)?.atomic_write(&format!("{folder}/{path}"), text.as_bytes())
}

/// Turn tracking on: every trackable file as it is on disk becomes its base.
pub fn start_tracking(root: &Path, automatic: bool) -> Result<Tracking, String> {
    // The paper's files first, through the classic rule, which also writes
    // the state the classic app reads.
    contained(root)?;
    start_review(root)?;
    complete(root, automatic)?;
    load_tracking(root)?.ok_or_else(|| REVIEW_OFF.to_string())
}

/// Give every trackable file without a base its present text, and record
/// that the bases now cover them all. A file the classic rule tracks is left
/// as it is: one without a base was made since review mode was turned on.
fn complete(root: &Path, automatic: bool) -> Result<(), String> {
    let Some(mut state) = read_state(root)? else {
        return Err(REVIEW_OFF.to_string());
    };
    contained(root)?;
    let (texts, others) = tracked_files(root)?;
    let directory = review_base_directory(root);
    for (path, text) in texts {
        if !is_reviewable_path(&path) && !directory.join(&path).exists() {
            write_private(root, BASE_DIRECTORY, &path, &text)?;
        }
    }
    state.skipped = others.into_iter().filter(|path| !state.excluded.contains(path)).collect();
    state.tracks_text = true;
    state.automatic = automatic;
    write_state(root, &state)
}

/// The project's tracked changes, or `None` while tracking is off.
pub fn load_tracking(root: &Path) -> Result<Option<Tracking>, String> {
    let Some(state) = read_state(root)? else {
        return Ok(None);
    };
    if !state.tracks_text {
        complete(root, state.automatic)?;
    }
    let Some(ReviewState { started_at, automatic, skipped, .. }) = read_state(root)? else {
        return Ok(None);
    };
    contained(root)?;
    let mut excluded: BTreeSet<String> = review_excluded(root)?.into_iter().collect();
    excluded.extend(skipped);
    let mut bases = BTreeMap::new();
    for (path, text) in private_files(root, BASE_DIRECTORY)? {
        match text {
            Some(text) => {
                bases.insert(path, text);
            }
            // Not read as a file made since: that one could be trashed.
            None => {
                excluded.insert(path);
            }
        }
    }
    let authors = private_files(root, AUTHORS_DIRECTORY)?
        .into_iter()
        .filter_map(|(path, raw)| Some((path, serde_json::from_str(&raw?).ok()?)))
        .collect();
    Ok(Some(Tracking { started_at, automatic, bases, excluded, authors }))
}

/// The files kept under `folder` for trackable paths, each with its text if
/// it can be read. The classic app's rule copies some this app does not
/// track (under a dot folder, say); those are passed over.
fn private_files(root: &Path, folder: &str) -> Result<Vec<(String, Option<String>)>, String> {
    let directory = root.join(folder);
    let mut files = Vec::new();
    if !directory.is_dir() {
        return Ok(files);
    }
    for entry in walkdir::WalkDir::new(&directory) {
        let entry = entry.map_err(err)?;
        // A ".tmp" is half written by a save that was interrupted.
        if !entry.file_type().is_file()
            || entry.path().extension().is_some_and(|extension| extension == "tmp")
        {
            continue;
        }
        let path = relative_to(&directory, entry.path())?;
        if is_tracked_location(root, &path) {
            files.push((path, fs::read_to_string(entry.path()).ok()));
        }
    }
    Ok(files)
}

/// Whether the writer's Track changes, or the setting, turned tracking on.
pub fn set_tracking_automatic(root: &Path, automatic: bool) -> Result<(), String> {
    let Some(mut state) = read_state(root)? else {
        return Err(REVIEW_OFF.to_string());
    };
    state.automatic = automatic;
    write_state(root, &state)
}

fn require_on(root: &Path, path: &str) -> Result<(), String> {
    if !is_tracked_location(root, path) {
        return Err(format!("{path} is not a file whose changes are tracked."));
    }
    // A save still on its way once tracking is off must not turn it back on.
    if read_state(root)?.is_none() {
        return Err(REVIEW_OFF.to_string());
    }
    Ok(())
}

/// Keep `base` as `path`'s base: an accept, or an edit that is not reviewed.
pub fn save_tracked_base(root: &Path, path: &str, base: &str) -> Result<(), String> {
    require_on(root, path)?;
    contained(root)?;
    write_private(root, BASE_DIRECTORY, path, base)
}

/// Forget `path`'s base: its deletion was accepted, or the new file it was
/// given to is gone.
pub fn remove_tracked_base(root: &Path, path: &str) -> Result<(), String> {
    require_on(root, path)?;
    remove_private(root, BASE_DIRECTORY, path)?;
    save_authorship(root, path, None)
}

fn remove_private(root: &Path, folder: &str, path: &str) -> Result<(), String> {
    contained(root)?;
    let relative = format!("{folder}/{path}");
    match fs::symlink_metadata(root.join(&relative)) {
        Ok(_) => ProjectDir::open(root)?.remove(&relative),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(err(error)),
    }
}

/// A rename or move of a file or folder takes its bases and their authors
/// along, so it is not read as one file deleted and another made.
pub fn move_tracked_bases(root: &Path, from: &str, to: &str) -> Result<(), String> {
    require_on(root, from)?;
    require_on(root, to)?;
    contained(root)?;
    for folder in [BASE_DIRECTORY, AUTHORS_DIRECTORY] {
        let (source, destination) = (format!("{folder}/{from}"), format!("{folder}/{to}"));
        if fs::symlink_metadata(root.join(&source)).is_ok() {
            // What an earlier file left at that name goes.
            if root.join(&destination).is_file() {
                remove_private(root, folder, to)?;
            }
            ProjectDir::open(root)?.move_file(&source, &destination)?;
        }
    }
    Ok(())
}

pub fn save_authorship(
    root: &Path, path: &str, authorship: Option<&Authorship>,
) -> Result<(), String> {
    if !is_tracked_location(root, path) || read_state(root)?.is_none() {
        return Ok(());
    }
    match authorship {
        Some(authorship) => {
            contained(root)?;
            let raw = serde_json::to_string(authorship).map_err(err)?;
            write_private(root, AUTHORS_DIRECTORY, path, &raw)
        }
        None => remove_private(root, AUTHORS_DIRECTORY, path),
    }
}

/// Turn tracking off: bases, authors and the marked PDF are deleted and the
/// project's files stay as they are.
pub fn stop_tracking(root: &Path) -> Result<(), String> {
    stop_review(root)
}

#[cfg(test)]
mod tests;
