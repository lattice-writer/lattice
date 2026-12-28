//! Intent, from the request to track changes in every format: every file
//! the tree lists as text up to 4 MB is tracked, the files on disk only ever
//! hold the edited text, and nothing is left once tracking stops.

use std::fs;

use super::*;
use crate::project::review_mode::REVIEW_DIRECTORY;
use crate::test_support::{symlink, TempDir};

fn project(label: &str) -> TempDir {
    let root = TempDir::new(label);
    root.write("main.tex", "Hello.\n");
    root.write("notes.md", "# Notes\n");
    root.write("scripts/plot.py", "print(1)\n");
    root
}

fn paths(tracking: &Tracking) -> Vec<&str> {
    tracking.bases.keys().map(String::as_str).collect()
}

#[test]
fn every_text_file_the_tree_lists_is_tracked_and_nothing_else() {
    let root = project("tracking-which");
    root.write("figure.png", b"\x89PNG\r\n\x1a\n\0\0");
    root.write("data.csv", "x".repeat(LARGEST_TRACKED_FILE as usize + 1));
    root.write("main.aux", "\\relax\n");
    root.write(".env", "KEY=1\n");
    root.write(".research/annotations.json", "{}");
    symlink("notes.md", root.join("link.md")).unwrap();

    let started = start_tracking(&root, false).unwrap();
    assert_eq!(paths(&started), ["main.tex", "notes.md", "scripts/plot.py"]);
    // Listed but not tracked, so never offered for deletion as new.
    assert!(started.excluded.contains("data.csv"));
    assert!(started.excluded.contains("figure.png"));
    assert_eq!(untracked_reason(&root, "data.csv"), Some(Untracked::TooLarge));
    assert_eq!(untracked_reason(&root, "figure.png"), Some(Untracked::NotText));
    assert_eq!(untracked_reason(&root, ".env"), Some(Untracked::Hidden));
    assert_eq!(untracked_reason(&root, "main.aux"), Some(Untracked::Hidden));
    assert_eq!(untracked_reason(&root, "link.md"), Some(Untracked::Link));
    assert_eq!(untracked_reason(&root, "gone.md"), None);
}

#[test]
fn review_mode_already_on_is_not_read_as_every_other_file_being_new() {
    let root = project("tracking-upgrade");
    start_review(&root).unwrap();
    root.write("made-since.tex", "New.\n");

    let loaded = load_tracking(&root).unwrap().unwrap();
    assert_eq!(paths(&loaded), ["main.tex", "notes.md", "scripts/plot.py"]);
    assert_eq!(loaded.bases["notes.md"], "# Notes\n");
    // Once only: a file made after this is new.
    root.write("later.md", "Later.\n");
    let again = load_tracking(&root).unwrap().unwrap();
    assert!(!again.bases.contains_key("later.md"));
    assert!(!again.excluded.contains("later.md"));
}

#[test]
fn accepting_never_touches_the_file_and_stopping_leaves_nothing() {
    let root = project("tracking-accept");
    start_tracking(&root, false).unwrap();
    root.write("notes.md", "# Notes, edited\n");

    save_tracked_base(&root, "notes.md", "# Notes, edited\n").unwrap();
    assert_eq!(fs::read_to_string(root.join("notes.md")).unwrap(), "# Notes, edited\n");
    assert_eq!(load_tracking(&root).unwrap().unwrap().bases["notes.md"], "# Notes, edited\n");

    stop_tracking(&root).unwrap();
    assert!(!root.join(REVIEW_DIRECTORY).exists());
    assert_eq!(fs::read_to_string(root.join("notes.md")).unwrap(), "# Notes, edited\n");
    // A save still on its way does not turn tracking back on.
    assert!(save_tracked_base(&root, "notes.md", "late").is_err());
    assert!(load_tracking(&root).unwrap().is_none());
}

#[test]
fn a_renamed_folder_takes_its_bases_and_authors_along() {
    let root = project("tracking-rename");
    start_tracking(&root, false).unwrap();
    let mut authorship = Authorship::new("print(1)\n");
    authorship.record(&[(6..7, "2".into())], Some(&Author::Agent));
    save_authorship(&root, "scripts/plot.py", Some(&authorship)).unwrap();

    fs::rename(root.join("scripts"), root.join("code")).unwrap();
    move_tracked_bases(&root, "scripts", "code").unwrap();

    let loaded = load_tracking(&root).unwrap().unwrap();
    assert_eq!(paths(&loaded), ["code/plot.py", "main.tex", "notes.md"]);
    let kept = load_authorship(&root, "code/plot.py").unwrap();
    assert_eq!(kept.authors(6..7), [Author::Agent]);
}

#[test]
fn a_base_outside_the_tracked_places_is_refused() {
    let root = project("tracking-outside");
    start_tracking(&root, false).unwrap();
    for path in ["../out.md", ".env", ".research/x.md", "main.aux"] {
        assert!(save_tracked_base(&root, path, "x").is_err(), "{path}");
    }
}
