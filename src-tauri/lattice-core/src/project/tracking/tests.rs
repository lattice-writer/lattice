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
    let kept = &loaded.authors["code/plot.py"];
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

/// Intent: rejecting, and taking a rejection back, replace only what was
/// reviewed.
#[test]
fn a_decision_leaves_a_file_written_since_the_review_as_it_is() {
    let root = project("tracking-decide");
    start_tracking(&root, false).unwrap();
    let read = |path: &str| fs::read_to_string(root.join(path)).unwrap();
    root.write("notes.md", "# Agent\n");

    root.write("notes.md", "# Written after the review\n");
    assert!(replace_tracked(&root, "notes.md", Some("# Agent\n"), Some("# Notes\n")).is_err());
    assert_eq!(read("notes.md"), "# Written after the review\n");

    let reviewed = "# Written after the review\n";
    replace_tracked(&root, "notes.md", Some(reviewed), Some("# Notes\n")).unwrap();
    assert_eq!(read("notes.md"), "# Notes\n");
    // Taking it back after another write leaves that write.
    root.write("notes.md", "# Typed since\n");
    assert!(replace_tracked(&root, "notes.md", Some("# Notes\n"), Some(reviewed)).is_err());
    assert_eq!(read("notes.md"), "# Typed since\n");

    // A deleted file made again under its name is not replaced.
    fs::remove_file(root.join("main.tex")).unwrap();
    root.write("main.tex", "Made again.\n");
    assert!(replace_tracked(&root, "main.tex", None, Some("Hello.\n")).is_err());
    assert_eq!(read("main.tex"), "Made again.\n");
}

#[test]
fn a_deletion_is_put_back_and_its_base_and_new_files_are_forgotten_on_accept() {
    let root = project("tracking-new-deleted");
    start_tracking(&root, false).unwrap();
    fs::remove_file(root.join("notes.md")).unwrap();
    replace_tracked(&root, "notes.md", None, Some("# Notes\n")).unwrap();
    assert_eq!(fs::read_to_string(root.join("notes.md")).unwrap(), "# Notes\n");

    fs::remove_file(root.join("notes.md")).unwrap();
    remove_tracked_base(&root, "notes.md").unwrap();
    root.write("new.md", "New.\n");
    save_tracked_base(&root, "new.md", "New.\n").unwrap();
    let loaded = load_tracking(&root).unwrap().unwrap();
    assert_eq!(paths(&loaded), ["main.tex", "new.md", "scripts/plot.py"]);
}

#[test]
fn a_file_of_four_mebibytes_is_tracked_and_one_byte_more_is_not() {
    let root = project("tracking-size");
    root.write("edge.txt", "x".repeat(4_194_304));
    root.write("over.txt", "x".repeat(4_194_305));
    let started = start_tracking(&root, false).unwrap();
    assert!(started.bases.contains_key("edge.txt"));
    assert!(started.excluded.contains("over.txt"));
    // Grown past it after its base was taken: not deletable as if gone.
    root.write("edge.txt", "x".repeat(4_194_305));
    assert_eq!(find_tracked(&root, "edge.txt"), Found::Untracked(Untracked::TooLarge));
    assert!(replace_tracked(&root, "edge.txt", None, None).is_err());
    assert!(root.join("edge.txt").is_file());
}

/// The classic app's copies of files this app does not track are not offered
/// back, and a linked private folder is not written through.
#[test]
fn private_copies_stay_to_tracked_files_inside_the_project() {
    let root = project("tracking-private");
    root.write(".hidden/a.tex", "Hidden.\n");
    root.write("target/a.bib", "@misc{a}\n");
    let started = start_tracking(&root, false).unwrap();
    assert_eq!(paths(&started), ["main.tex", "notes.md", "scripts/plot.py"]);

    let outside = TempDir::new("tracking-outside-target");
    let base = root.join(".research/review/base/scripts");
    fs::remove_dir_all(&base).unwrap();
    symlink(&*outside, &base).unwrap();
    assert!(save_tracked_base(&root, "scripts/plot.py", "x").is_err());
    assert!(!outside.join("plot.py").exists());
}
