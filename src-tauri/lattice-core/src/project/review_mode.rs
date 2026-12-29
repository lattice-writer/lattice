//! Review mode's bases (`.research/review/`): the text each of the paper's
//! files is reviewed against, so the writer's edits since can be shown as
//! tracked changes (src/history/review-mode-*.ts) and marked in the PDF
//! (`latex::review_changes_pdf`).
//!
//! The writer's files keep their edits, as a document in Word does with
//! Track Changes on; the bases are copies under `base/`, mirroring the
//! project's paths. Turning review mode on copies every `.tex` and `.bib` in;
//! accepting a change rewrites one copy; turning it off deletes the folder,
//! all but any text held in `held/` (`project::tracking`) and a `build/`
//! still in use, and touches nothing else. `review.json` says review mode is on, when it
//! was turned on, and which files it left out: a base written after it was
//! turned off (a save still on its way) is refused rather than turning it back
//! on.

use super::paths::{relative_to, validate_transaction_path};
use crate::util::err;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

pub const REVIEW_DIRECTORY: &str = ".research/review";
const BASE_DIRECTORY: &str = ".research/review/base";
const STATE_PATH: &str = ".research/review/review.json";
/// A file bigger than this is generated (a data table), not written; it is left out of review.
const LARGEST_REVIEWED_FILE: u64 = 4 * 1024 * 1024;
/// How many folders deep (the file counting as one) review mode looks.
const DEEPEST_REVIEWED_FILE: usize = 8;

const REVIEW_OFF: &str = "Review mode is off in this project.";

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ReviewState {
    pub(super) started_at: String,
    #[serde(default)]
    pub(super) excluded: Vec<String>,
    /// The bases cover every text file (`super::tracking`), not the paper's alone.
    #[serde(default)]
    pub(super) tracks_text: bool,
    /// See `super::tracking::Tracking::automatic`.
    #[serde(default)]
    pub(super) automatic: bool,
    /// Files other than the paper's that tracking left without a base.
    #[serde(default)]
    pub(super) skipped: Vec<String>,
}

/// Review mode as a project has it: when it was turned on, each file's base
/// by path, and the reviewable files it left out (too big, or not text),
/// which are never tracked rather than tracked as made since.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewBases {
    pub started_at: String,
    pub bases: BTreeMap<String, String>,
    pub excluded: Vec<String>,
}

/// The files review mode tracks: the paper's LaTeX and its bibliography, up to eight folders deep.
pub fn is_reviewable_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    (lower.ends_with(".tex") || lower.ends_with(".bib"))
        && path.split('/').count() <= DEEPEST_REVIEWED_FILE
}

/// Where the bases are, mirroring the project's own paths.
pub fn review_base_directory(root: &Path) -> PathBuf {
    root.join(BASE_DIRECTORY)
}

/// Whether the bases' folder is there. An older version or another program can
/// leave review mode on without it, and every file would then read as made
/// since, so Reject all would take them to the Trash. `load_review` reads that
/// as off; `load_tracking` starts an older version's project over instead.
pub(super) fn has_bases(root: &Path) -> bool {
    review_base_directory(root).is_dir()
}

pub(super) fn read_state(root: &Path) -> Result<Option<ReviewState>, String> {
    match fs::read_to_string(root.join(STATE_PATH)) {
        Ok(raw) => serde_json::from_str(&raw).map(Some).map_err(err),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(err(error)),
    }
}

/// Every reviewable file under `directory`, by path relative to it, and the
/// ones left out (too big, or not text); `skip_research` leaves out Lattice's
/// own folder.
pub(super) fn reviewable_files(
    directory: &Path, skip_research: bool,
) -> Result<(BTreeMap<String, String>, Vec<String>), String> {
    let mut files = BTreeMap::new();
    let mut excluded = Vec::new();
    if !directory.is_dir() {
        return Ok((files, excluded));
    }
    let entries = WalkDir::new(directory)
        .max_depth(DEEPEST_REVIEWED_FILE)
        .into_iter()
        .filter_entry(|entry| {
            !(skip_research && entry.depth() == 1 && entry.file_name() == ".research")
                && !(entry.depth() > 0 && entry.file_type().is_dir() && entry.file_name() == ".git")
        });
    for entry in entries.filter_map(Result::ok) {
        if !entry.file_type().is_file() {
            continue;
        }
        let relative = relative_to(directory, entry.path())?;
        if !is_reviewable_path(&relative) {
            continue;
        }
        let small = entry.metadata().is_ok_and(|metadata| metadata.len() <= LARGEST_REVIEWED_FILE);
        // A file that is not text (a stray binary named .tex) has no changes to show.
        match fs::read_to_string(entry.path()) {
            Ok(text) if small => {
                files.insert(relative, text);
            }
            _ => excluded.push(relative),
        }
    }
    excluded.sort();
    Ok((files, excluded))
}

/// The project's review mode, or `None` while it is off.
pub fn load_review(root: &Path) -> Result<Option<ReviewBases>, String> {
    let Some(state) = read_state(root)? else { return Ok(None) };
    if !has_bases(root) {
        return Ok(None);
    }
    let (bases, _) = reviewable_files(&review_base_directory(root), false)?;
    Ok(Some(ReviewBases { started_at: state.started_at, bases, excluded: state.excluded }))
}

/// The reviewable files review mode left out when it was turned on; none while it is off.
pub fn review_excluded(root: &Path) -> Result<Vec<String>, String> {
    Ok(read_state(root)?.map(|state| state.excluded).unwrap_or_default())
}

/// Every reviewable file's text in the project now, made since review mode
/// was turned on or not: what an Overleaf sync is about to change.
pub fn reviewable_texts(root: &Path) -> Result<BTreeMap<String, String>, String> {
    Ok(reviewable_files(root, true)?.0)
}

/// Turn review mode on: every reviewable file as it is on disk becomes its base.
pub fn start_review(root: &Path) -> Result<ReviewBases, String> {
    stop_review(root)?;
    let (bases, excluded) = reviewable_files(root, true)?;
    let directory = review_base_directory(root);
    fs::create_dir_all(&directory).map_err(err)?;
    for (path, text) in &bases {
        write_file(&directory.join(path), text)?;
    }
    let state = ReviewState {
        started_at: Utc::now().to_rfc3339(),
        excluded,
        tracks_text: false,
        automatic: false,
        skipped: Vec::new(),
    };
    write_state(root, &state)?;
    Ok(ReviewBases { started_at: state.started_at, bases, excluded: state.excluded })
}

/// Keep `base` as `path`'s base: an accept, or a co-author's edit carried into it.
pub fn save_review_base(root: &Path, path: &str, base: &str) -> Result<(), String> {
    validate_transaction_path(path)?;
    if !is_reviewable_path(path) || path.starts_with(".research/") {
        return Err(format!("{path} is not a file review mode tracks."));
    }
    if read_state(root)?.is_none() {
        return Err(REVIEW_OFF.to_string());
    }
    write_file(&review_base_directory(root).join(path), base)
}

/// Turn review mode off: the bases, and the PDF with changes marked, are deleted.
pub fn stop_review(root: &Path) -> Result<(), String> {
    let directory = root.join(REVIEW_DIRECTORY);
    let gone = |removed: std::io::Result<()>| match removed {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(err(error)),
        _ => Ok(()),
    };
    // A linked folder is removed as a link, never emptied through it.
    if fs::symlink_metadata(&directory).is_ok_and(|found| found.file_type().is_symlink()) {
        return gone(fs::remove_dir_all(&directory));
    }
    // First, so that whatever fails after it leaves review mode off, never on
    // with its bases half gone.
    gone(fs::remove_file(root.join(STATE_PATH)))?;
    // A file a rejection could not put back waits in `held/`, and is its only
    // copy. An empty `held/` goes with the rest.
    let held = directory.join("held");
    let _ = fs::remove_dir(&held);
    // latexdiff, cancelled a moment ago, can still stand in `build/`, which
    // Windows then refuses to delete. The next build writes over it.
    let build = directory.join("build");
    let _ = fs::remove_dir_all(&build);
    let entries = match fs::read_dir(&directory) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        entries => entries.map_err(err)?,
    };
    for entry in entries {
        let entry = entry.map_err(err)?;
        if entry.path() == held || entry.path() == build {
            continue;
        }
        if entry.file_type().map_err(err)?.is_dir() {
            gone(fs::remove_dir_all(entry.path()))?;
        } else {
            gone(fs::remove_file(entry.path()))?;
        }
    }
    // Stays while it holds a held copy or a busy build.
    let _ = fs::remove_dir(&directory);
    Ok(())
}

pub(super) fn write_state(root: &Path, state: &ReviewState) -> Result<(), String> {
    let raw = serde_json::to_string_pretty(state).map_err(err)?;
    write_file(&root.join(STATE_PATH), &format!("{raw}\n"))
}

/// Written whole beside itself and renamed over, so a base is never half there.
pub(super) fn write_file(path: &Path, text: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(err)?;
    }
    let temporary = path.with_extension(format!("lattice-{}.tmp", uuid::Uuid::new_v4()));
    fs::write(&temporary, text).map_err(err)?;
    fs::rename(&temporary, path).map_err(|error| {
        let _ = fs::remove_file(&temporary);
        err(error)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    #[test]
    fn turning_review_on_copies_the_paper_s_files_and_nothing_else() {
        let root = TempDir::new("review-start");
        root.write("main.tex", "Hello.\n");
        root.write("chapters/intro.tex", "Intro.\n");
        root.write("refs.bib", "@article{a}\n");
        root.write("figure.pdf", "%PDF");
        root.write(".research/annotations.json", "{}");
        assert!(load_review(&root).unwrap().is_none());

        let started = start_review(&root).unwrap();
        assert_eq!(
            started.bases.keys().collect::<Vec<_>>(),
            ["chapters/intro.tex", "main.tex", "refs.bib"]
        );
        // The writer's files are left as they were.
        assert_eq!(fs::read_to_string(root.join("main.tex")).unwrap(), "Hello.\n");

        let loaded = load_review(&root).unwrap().unwrap();
        assert_eq!(loaded.started_at, started.started_at);
        assert_eq!(loaded.bases.get("chapters/intro.tex").map(String::as_str), Some("Intro.\n"));
        assert!(loaded.excluded.is_empty());
    }

    #[test]
    fn files_left_out_of_review_are_named_so_they_are_not_tracked_as_new() {
        let root = TempDir::new("review-excluded");
        root.write("main.tex", "Hello.\n");
        root.write("table.tex", "x".repeat(LARGEST_REVIEWED_FILE as usize + 1));
        root.write("latin1.tex", [0x63, 0x61, 0x66, 0xe9]);
        let deep = "a/b/c/d/e/f/g/h/deep.tex";
        root.write(deep, "Deep.\n");

        let started = start_review(&root).unwrap();
        assert_eq!(started.bases.keys().collect::<Vec<_>>(), ["main.tex"]);
        assert_eq!(started.excluded, ["latin1.tex", "table.tex"]);
        // Turned on in another window, or read again after a restart: still left out.
        assert_eq!(load_review(&root).unwrap().unwrap().excluded, ["latin1.tex", "table.tex"]);
        assert_eq!(review_excluded(&root).unwrap(), ["latin1.tex", "table.tex"]);
        // Deeper than review mode looks: not a file it tracks at all.
        assert!(!is_reviewable_path(deep));
        assert!(is_reviewable_path("a/b/c/d/e/f/g/main.tex"));
        assert!(save_review_base(&root, deep, "x").is_err());

        stop_review(&root).unwrap();
        assert!(review_excluded(&root).unwrap().is_empty());
    }

    #[test]
    fn the_texts_before_a_sync_include_files_made_since_review_mode_was_turned_on() {
        let root = TempDir::new("review-texts");
        root.write("main.tex", "Hello.\n");
        start_review(&root).unwrap();
        root.write("new.tex", "Made since.\n");
        let texts = reviewable_texts(&root).unwrap();
        assert_eq!(texts.keys().collect::<Vec<_>>(), ["main.tex", "new.tex"]);
    }

    #[test]
    fn an_accept_rewrites_one_base_and_turning_off_deletes_them_all() {
        let root = TempDir::new("review-save");
        root.write("main.tex", "Hello.\n");
        start_review(&root).unwrap();
        save_review_base(&root, "main.tex", "Hello, world.\n").unwrap();
        assert_eq!(load_review(&root).unwrap().unwrap().bases["main.tex"], "Hello, world.\n");
        assert!(save_review_base(&root, "../outside.tex", "x").is_err());
        assert!(save_review_base(&root, "figure.pdf", "x").is_err());

        stop_review(&root).unwrap();
        assert!(!root.join(REVIEW_DIRECTORY).exists());
        assert_eq!(fs::read_to_string(root.join("main.tex")).unwrap(), "Hello.\n");
        // A save still on its way once review mode is off does not turn it back on.
        assert_eq!(save_review_base(&root, "main.tex", "late").unwrap_err(), REVIEW_OFF);
        assert!(load_review(&root).unwrap().is_none());
    }
}
