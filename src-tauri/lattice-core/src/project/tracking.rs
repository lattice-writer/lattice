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
    stop_review, write_file, write_state, ReviewState,
};
use super::tree::{
    classify_file_bytes, project_tree_path_visible, scan_tree, tree_files, ContentKind, TreeView,
};
use crate::util::err;

pub use authors::{Author, Authorship, Touch};

mod authors;

/// The largest file changes are tracked in; a bigger one is generated data.
pub const LARGEST_TRACKED_FILE: u64 = 4 * 1024 * 1024;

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

/// Why `relative` cannot be tracked, or `None` when it can (a file that is
/// not there can, so its deletion shows).
pub fn untracked_reason(root: &Path, relative: &str) -> Option<Untracked> {
    if !is_tracked_location(root, relative) {
        return Some(Untracked::Hidden);
    }
    let path = root.join(relative);
    let Ok(metadata) = fs::symlink_metadata(&path) else {
        return None;
    };
    if metadata.file_type().is_symlink() || safe_path(root, relative).is_err() {
        return Some(Untracked::Link);
    }
    if !metadata.is_file() {
        return Some(Untracked::NotText);
    }
    if metadata.len() > LARGEST_TRACKED_FILE {
        return Some(Untracked::TooLarge);
    }
    match fs::read(&path) {
        Ok(bytes) if classify_file_bytes(&bytes) == ContentKind::Text => None,
        _ => Some(Untracked::NotText),
    }
}

/// The text of `relative` as it is on disk, if it is there and trackable.
pub fn tracked_text(root: &Path, relative: &str) -> Option<String> {
    if untracked_reason(root, relative).is_some() {
        return None;
    }
    fs::read_to_string(root.join(relative)).ok()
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

/// Turn tracking on: every trackable file as it is on disk becomes its base.
pub fn start_tracking(root: &Path, automatic: bool) -> Result<Tracking, String> {
    // The paper's files first, through the classic rule, which also writes
    // the state the classic app reads.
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
    let (texts, others) = tracked_files(root)?;
    let directory = review_base_directory(root);
    for (path, text) in texts {
        if !is_reviewable_path(&path) && !directory.join(&path).exists() {
            write_file(&directory.join(&path), &text)?;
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
    let directory = review_base_directory(root);
    let mut bases = BTreeMap::new();
    if directory.is_dir() {
        for entry in walkdir::WalkDir::new(&directory).into_iter().filter_map(Result::ok) {
            if !entry.file_type().is_file() {
                continue;
            }
            // A base half written by a save that was interrupted is no file.
            if entry.path().extension().is_some_and(|extension| extension == "tmp") {
                continue;
            }
            if let Ok(text) = fs::read_to_string(entry.path()) {
                bases.insert(relative_to(&directory, entry.path())?, text);
            }
        }
    }
    let mut excluded: BTreeSet<String> = review_excluded(root)?.into_iter().collect();
    excluded.extend(skipped);
    Ok(Some(Tracking { started_at, automatic, bases, excluded }))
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
    write_file(&review_base_directory(root).join(path), base)
}

/// Forget `path`'s base: its deletion was accepted, or the new file it was
/// given to is gone.
pub fn remove_tracked_base(root: &Path, path: &str) -> Result<(), String> {
    require_on(root, path)?;
    remove(&review_base_directory(root).join(path))?;
    save_authorship(root, path, None)
}

fn remove(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(err(error)),
        _ => Ok(()),
    }
}

/// A rename or move of a file or folder takes its bases and their authors
/// along, so it is not read as one file deleted and another made.
pub fn move_tracked_bases(root: &Path, from: &str, to: &str) -> Result<(), String> {
    require_on(root, from)?;
    require_on(root, to)?;
    for directory in [review_base_directory(root), root.join(AUTHORS_DIRECTORY)] {
        let (source, destination) = (directory.join(from), directory.join(to));
        if fs::symlink_metadata(&source).is_err() {
            continue;
        }
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent).map_err(err)?;
        }
        fs::rename(&source, &destination).map_err(err)?;
    }
    Ok(())
}

/// Who wrote into `path` since its base, as last kept.
pub fn load_authorship(root: &Path, path: &str) -> Option<Authorship> {
    let raw = fs::read_to_string(root.join(AUTHORS_DIRECTORY).join(path)).ok()?;
    serde_json::from_str(&raw).ok()
}

pub fn save_authorship(
    root: &Path, path: &str, authorship: Option<&Authorship>,
) -> Result<(), String> {
    if !is_tracked_location(root, path) || read_state(root)?.is_none() {
        return Ok(());
    }
    let file = root.join(AUTHORS_DIRECTORY).join(path);
    match authorship {
        Some(authorship) => write_file(&file, &serde_json::to_string(authorship).map_err(err)?),
        None => remove(&file),
    }
}

/// Reject a new file: it goes to the Trash, where the writer can get it back.
pub fn trash_tracked_file(root: &Path, path: &str) -> Result<(), String> {
    require_on(root, path)?;
    super::editor_images::to_trash(&safe_path(root, path)?)
}

/// Turn tracking off: bases, authors and the marked PDF are deleted and the
/// project's files stay as they are.
pub fn stop_tracking(root: &Path) -> Result<(), String> {
    stop_review(root)
}

#[cfg(test)]
mod tests;
