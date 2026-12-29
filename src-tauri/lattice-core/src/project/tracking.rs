//! What the native app tracks changes in: every file the project tree lists
//! as text, not only the paper's LaTeX and bibliography, which is all the
//! classic app tracks ([`super::is_reviewable_path`] stays its rule).
//!
//! Both apps share `.research/review/` ([`super::review_mode`]). The state
//! file says whether the bases cover every text file (`tracksText`): review
//! mode turned on by the classic app, or before this app tracked them all,
//! left the other files without one, and they are given their present text
//! rather than read as made since.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::io::{ErrorKind, Write as _};
use std::path::{Component, Path, PathBuf};

use chrono::Utc;
use serde::Serialize;

use super::paths::{relative_to, safe_path, validate_transaction_path};
use super::review_mode::{
    has_bases, is_reviewable_path, read_state, review_base_directory, review_excluded,
    reviewable_files, stop_review, write_state, ReviewState, REVIEW_DIRECTORY,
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
/// Where a file on its way to the Trash is looked at once more.
const HELD_DIRECTORY: &str = ".research/review/held";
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

/// The paths among `paths` that are there only because the disk ignores case
/// (or the form of an accent), each with the spelling it is listed under: a
/// case-only rename leaves the old name opening the same file, which must
/// not be read, written or trashed as a second one.
pub fn respellings<'a>(
    root: &Path, paths: impl IntoIterator<Item = &'a String>,
) -> BTreeMap<String, String> {
    let mut listings = HashMap::new();
    paths
        .into_iter()
        .filter_map(|path| Some((path.clone(), listed_as(root, path, &mut listings)?)))
        .collect()
}

/// The other spelling `relative` is listed under, if it has one.
fn listed_as(
    root: &Path, relative: &str, listings: &mut HashMap<PathBuf, Vec<fs::DirEntry>>,
) -> Option<String> {
    let mut folder = root.to_path_buf();
    let mut listed = Vec::new();
    let mut respelled = false;
    for name in relative.split('/') {
        let found = fs::symlink_metadata(folder.join(name)).ok()?;
        let entries = listings.entry(folder.clone()).or_insert_with(|| {
            fs::read_dir(&folder).map(|read| read.flatten().collect()).unwrap_or_default()
        });
        let actual = if entries.iter().any(|entry| entry.file_name() == name) {
            name.to_string()
        } else {
            respelled = true;
            let lower = name.to_lowercase();
            entries
                .iter()
                .find(|entry| entry.file_name().to_string_lossy().to_lowercase() == lower)
                .or_else(|| entries.iter().find(|entry| same_file(entry, &found)))?
                .file_name()
                .into_string()
                .ok()?
        };
        folder.push(&actual);
        listed.push(actual);
    }
    respelled.then(|| listed.join("/"))
}

#[cfg(unix)]
fn same_file(entry: &fs::DirEntry, other: &fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    entry.metadata().is_ok_and(|found| (found.dev(), found.ino()) == (other.dev(), other.ino()))
}

#[cfg(not(unix))]
fn same_file(_: &fs::DirEntry, _: &fs::Metadata) -> bool {
    false
}

/// Whether something is at `relative` under exactly that name.
fn is_there_exactly(root: &Path, relative: &str) -> bool {
    fs::symlink_metadata(root.join(relative)).is_ok()
        && listed_as(root, relative, &mut HashMap::new()).is_none()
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
    if !respellings(root, [&path.to_string()]).is_empty() {
        return Err(changed_since(path));
    }
    let current = match find_tracked(root, path) {
        Found::Text(text) => Some(text),
        Found::Absent => None,
        Found::Untracked(_) => {
            return Err(format!("{path} is not a file whose changes are tracked."));
        }
    };
    if current.as_deref().map(breaks_normalized) != expected.map(breaks_normalized) {
        return Err(changed_since(path));
    }
    // What was read may be written over at any moment from here: each change
    // below looks again at the point where it takes effect.
    #[cfg(test)]
    tests::interleave();
    match (current, next) {
        (None, None) => Ok(()),
        (Some(current), None) => trash_reviewed(root, path, &current),
        (None, Some(next)) => {
            create_new(&safe_path(root, path)?, next.as_bytes()).map_err(|error| {
                if error.kind() == ErrorKind::AlreadyExists {
                    changed_since(path)
                } else {
                    err(error)
                }
            })?;
            crate::bib_turn_guard::note_write(root, path);
            Ok(())
        }
        (Some(current), Some(next)) => {
            let crlf = current.contains("\r\n")
                && current.matches('\n').count() == current.matches("\r\n").count();
            let next = breaks_normalized(next);
            let next = if crlf { next.replace('\n', "\r\n") } else { next };
            let path = path.to_string();
            super::history::apply_editor_transaction(root, path, next, None, Some(current))?;
            Ok(())
        }
    }
}

fn changed_since(path: &str) -> String {
    format!("{path} changed after it was reviewed, so it was left as it is.")
}

/// Write a file only where there is none.
fn create_new(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::OpenOptions::new().write(true).create_new(true).open(path)?.write_all(bytes)
}

/// Move `path` to the Trash if it still holds `reviewed`. It is moved aside
/// first, so what goes is what was compared and a later write to `path` makes
/// a new file rather than following the old one into the Trash.
fn trash_reviewed(root: &Path, path: &str, reviewed: &str) -> Result<(), String> {
    contained(root)?;
    let source = safe_path(root, path)?;
    let folder = root.join(HELD_DIRECTORY).join(uuid::Uuid::new_v4().to_string());
    fs::create_dir_all(&folder).map_err(err)?;
    let held = folder.join(source.file_name().unwrap_or_default());
    fs::rename(&source, &held).map_err(err)?;
    let found = fs::read(&held).map_err(err)?;
    let result =
        if breaks_normalized(&String::from_utf8_lossy(&found)) == breaks_normalized(reviewed) {
            super::editor_images::to_trash(&held)
                .map(|()| crate::bib_turn_guard::note_write(root, path))
        } else {
            Err(changed_since(path))
        };
    if held.exists() && ProjectDir::open(root)?.move_file(&relative_to(root, &held)?, path).is_err()
    {
        // A newer file has taken the name.
        return Err(format!("{path} changed; its earlier text is in {}.", held.display()));
    }
    let _ = fs::remove_dir(&folder);
    result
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

/// Every file the tree lists, unread; which of them are tracked is
/// [`find_tracked`]'s to say.
pub fn listed_files(root: &Path) -> Result<Vec<String>, String> {
    let nodes = scan_tree(root, TreeView::Project)?;
    Ok(tree_files(&nodes).into_iter().map(|node| node.path.clone()).collect())
}

/// Refuse a private folder that a link would take outside the project.
fn contained(root: &Path) -> Result<(), String> {
    for folder in [".research", REVIEW_DIRECTORY, BASE_DIRECTORY, AUTHORS_DIRECTORY, HELD_DIRECTORY]
    {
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
    contained(root)?;
    stop_review(root)?;
    let (texts, others) = tracked_files(root)?;
    // The classic app reads a paper file with neither a base nor a place on
    // this list as made since, and offers to remove it.
    let (classic, mut excluded) = reviewable_files(root, true)?;
    excluded.extend(classic.into_keys().filter(|path| !texts.contains_key(path)));
    fs::create_dir_all(review_base_directory(root)).map_err(err)?;
    for (path, text) in &texts {
        write_private(root, BASE_DIRECTORY, path, text)?;
    }
    let skipped = others.into_iter().filter(|path| !excluded.contains(path)).collect();
    let started_at = Utc::now().to_rfc3339();
    write_state(
        root,
        &ReviewState { started_at, excluded, tracks_text: true, automatic, skipped },
    )?;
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
    if !has_bases(root) {
        // Before tracking covered every text file, a project with no paper
        // file was left on with no base folder: it starts over from the
        // present texts, so it stays on and no file reads as new.
        return match state.tracks_text {
            true => Ok(None),
            false => start_tracking(root, state.automatic).map(Some),
        };
    }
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
    contained(root)?;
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
        // Another spelling's file: forgetting this name must not take it.
        Ok(_) if !is_there_exactly(root, &relative) => Ok(()),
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
        // Asked again after a case-only rename, the old spelling still opens
        // what has already moved.
        if is_there_exactly(root, &source) {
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
    contained(root)?;
    stop_review(root)
}

#[cfg(test)]
mod tests;
