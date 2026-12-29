//! Intent, from the request to track changes in every format: every file
//! the tree lists as text up to 4 MB is tracked, the files on disk only ever
//! hold the edited text, and nothing is left once tracking stops.

use std::cell::RefCell;
use std::fs;

use super::*;
use crate::project::review_mode::{start_review, REVIEW_DIRECTORY};
use crate::test_support::{symlink, TempDir};

thread_local! {
    static BETWEEN: RefCell<Option<Box<dyn FnOnce()>>> = const { RefCell::new(None) };
}

/// Another program's write, landing between a decision's read and its change.
pub(super) fn interleave() {
    if let Some(write) = BETWEEN.with(|between| between.borrow_mut().take()) {
        write();
    }
}

fn then_writes(path: std::path::PathBuf, text: &'static str) {
    BETWEEN.with(|between| {
        *between.borrow_mut() = Some(Box::new(move || fs::write(path, text).unwrap()));
    });
}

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
    authorship.record(&[(6..7, "2".into())], Some(&Author::Agent), false);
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

/// Intent: a write that lands while a decision is being made is kept, whether
/// the decision would rewrite, make or trash the file.
#[test]
fn a_write_between_the_read_and_the_change_is_kept() {
    let root = project("tracking-interleaved");
    start_tracking(&root, false).unwrap();
    let read = |path: &str| fs::read_to_string(root.join(path)).unwrap();

    then_writes(root.join("notes.md"), "Later.\n");
    assert!(replace_tracked(&root, "notes.md", Some("# Notes\n"), Some("# Old\n")).is_err());
    assert_eq!(read("notes.md"), "Later.\n");

    then_writes(root.join("made.md"), "Theirs.\n");
    assert!(replace_tracked(&root, "made.md", None, Some("Ours.\n")).is_err());
    assert_eq!(read("made.md"), "Theirs.\n");

    then_writes(root.join("main.tex"), "Kept.\n");
    assert!(replace_tracked(&root, "main.tex", Some("Hello.\n"), None).is_err());
    assert_eq!(read("main.tex"), "Kept.\n");
}

#[test]
fn a_deletion_is_put_back_and_its_base_and_new_files_are_forgotten_on_accept() {
    let root = project("tracking-new-deleted");
    start_tracking(&root, false).unwrap();
    fs::remove_file(root.join("notes.md")).unwrap();
    replace_tracked(&root, "notes.md", None, Some("# Notes\n")).unwrap();
    assert_eq!(fs::read_to_string(root.join("notes.md")).unwrap(), "# Notes\n");

    let mut authorship = Authorship::new("# Notes\n");
    authorship.deleted = Some(Author::Agent);
    save_authorship(&root, "notes.md", Some(&authorship)).unwrap();
    assert_eq!(
        load_tracking(&root).unwrap().unwrap().authors["notes.md"].everyone(),
        [Author::Agent]
    );

    fs::remove_file(root.join("notes.md")).unwrap();
    remove_tracked_base(&root, "notes.md").unwrap();
    root.write("new.md", "New.\n");
    save_tracked_base(&root, "new.md", "New.\n").unwrap();
    let loaded = load_tracking(&root).unwrap().unwrap();
    assert_eq!(paths(&loaded), ["main.tex", "new.md", "scripts/plot.py"]);
    assert!(loaded.authors.is_empty());
}

#[test]
fn a_file_of_four_mebibytes_is_tracked_and_one_byte_more_is_not() {
    let root = project("tracking-size");
    root.write("edge.txt", "x".repeat(4_194_304));
    root.write("over.txt", "x".repeat(4_194_305));
    let started = start_tracking(&root, false).unwrap();
    assert!(started.bases.contains_key("edge.txt"));
    assert!(started.excluded.contains("over.txt"));
    // Not `assert_eq`: a failure would print the whole file as one line.
    let whole = Found::Text("x".repeat(4_194_304));
    assert!(find_tracked(&root, "edge.txt") == whole, "a file of exactly 4 MiB is tracked");
    // Grown past it after its base was taken: not deletable as if gone.
    root.write("edge.txt", "x".repeat(4_194_305));
    let grown = find_tracked(&root, "edge.txt") == Found::Untracked(Untracked::TooLarge);
    assert!(grown, "one byte more is not");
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
    // Not even copied, and not read by the classic app as made since.
    assert!(!root.join(".research/review/base/.hidden").exists());
    assert!(!root.join(".research/review/base/target").exists());
    assert!(started.excluded.contains(".hidden/a.tex"));
    assert!(started.excluded.contains("target/a.bib"));

    let outside = TempDir::new("tracking-outside-target");
    let base = root.join(".research/review/base/scripts");
    fs::remove_dir_all(&base).unwrap();
    symlink(&*outside, &base).unwrap();
    assert!(save_tracked_base(&root, "scripts/plot.py", "x").is_err());
    assert!(!outside.join("plot.py").exists());

    // Nor is a linked review folder switched or removed through.
    let kept = TempDir::new("tracking-outside-review");
    let state = fs::read_to_string(root.join(".research/review/review.json")).unwrap();
    kept.write("review/review.json", &state);
    fs::remove_dir_all(root.join(".research")).unwrap();
    symlink(&*kept, root.join(".research")).unwrap();
    assert!(set_tracking_automatic(&root, true).is_err());
    assert!(stop_tracking(&root).is_err());
    assert_eq!(fs::read_to_string(kept.join("review/review.json")).unwrap(), state);
}

/// Intent: a rename keeps a file's original through every later step, and a
/// rejection never writes or trashes through a name the file no longer has.
/// Only a disk that ignores case has two names open one file.
#[test]
fn a_case_only_rename_keeps_the_original_through_what_follows() {
    let root = project("tracking-case");
    start_tracking(&root, false).unwrap();
    if !root.join("NOTES.md").is_file() {
        return;
    }
    root.write("notes.md", "# Edited\n");
    ProjectDir::open(&root).unwrap().move_file("notes.md", "Notes.md").unwrap();
    let old = "notes.md".to_string();
    assert_eq!(respellings(&root, [&old]), BTreeMap::from([(old.clone(), "Notes.md".to_string())]));
    assert!(replace_tracked(&root, "notes.md", Some("# Edited\n"), None).is_err());
    assert_eq!(fs::read_to_string(root.join("Notes.md")).unwrap(), "# Edited\n");

    // The window that renamed and the watcher may both ask.
    move_tracked_bases(&root, "notes.md", "Notes.md").unwrap();
    move_tracked_bases(&root, "notes.md", "Notes.md").unwrap();
    remove_tracked_base(&root, "notes.md").unwrap();
    let loaded = load_tracking(&root).unwrap().unwrap();
    assert_eq!(paths(&loaded), ["Notes.md", "main.tex", "scripts/plot.py"]);
    assert_eq!(loaded.bases["Notes.md"], "# Notes\n");

    replace_tracked(&root, "Notes.md", Some("# Edited\n"), Some("# Notes\n")).unwrap();
    assert_eq!(fs::read_to_string(root.join("Notes.md")).unwrap(), "# Notes\n");
}

/// Intent: a copy a rejection could not put back is someone's only one.
#[test]
fn a_held_copy_outlives_tracking() {
    let root = project("tracking-held");
    start_tracking(&root, false).unwrap();
    root.write(".research/review/held/a/notes.md", "Theirs.\n");
    stop_tracking(&root).unwrap();
    let held = root.join(".research/review/held/a/notes.md");
    assert_eq!(fs::read_to_string(&held).unwrap(), "Theirs.\n");
    assert!(load_tracking(&root).unwrap().is_none());
    assert!(!root.join(".research/review/base").exists());
    start_tracking(&root, false).unwrap();
    assert_eq!(fs::read_to_string(&held).unwrap(), "Theirs.\n");
}

/// What a program still using `file` does to its folder: the file cannot be
/// deleted until this is dropped.
#[cfg(unix)]
fn busy(file: &std::path::Path) -> impl Drop {
    use std::os::unix::fs::PermissionsExt;
    struct Release(std::path::PathBuf);
    impl Drop for Release {
        fn drop(&mut self) {
            let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o755));
        }
    }
    let folder = file.parent().unwrap();
    fs::set_permissions(folder, fs::Permissions::from_mode(0o555)).unwrap();
    Release(folder.to_path_buf())
}

#[cfg(windows)]
fn busy(file: &std::path::Path) -> fs::File {
    use std::os::windows::fs::OpenOptionsExt;
    fs::OpenOptions::new().read(true).share_mode(0).open(file).unwrap()
}

/// Intent: tracking turned off is off, even while the marked PDF's build
/// folder cannot be deleted, so no later open reads every file as new.
#[test]
fn stopping_turns_tracking_off_while_the_build_folder_cannot_go() {
    let root = project("tracking-busy-build");
    start_tracking(&root, false).unwrap();
    root.write(".research/review/build/newer/main.log", "busy\n");
    let _held = busy(&root.join(".research/review/build/newer/main.log"));

    stop_tracking(&root).unwrap();
    assert!(load_tracking(&root).unwrap().is_none());
    assert!(!root.join(".research/review/base").exists());
    // And it can be turned on again meanwhile.
    assert_eq!(paths(&start_tracking(&root, false).unwrap()).len(), 3);
}

/// Intent: tracking left on with no original at all never offers every file
/// as new, for Reject all to take to the Trash.
#[test]
fn tracking_with_no_originals_left_reads_as_off() {
    let root = project("tracking-no-bases");
    start_tracking(&root, false).unwrap();
    fs::remove_dir_all(root.join(".research/review/base")).unwrap();
    assert!(load_tracking(&root).unwrap().is_none());
    assert!(crate::project::review_mode::load_review(&root).unwrap().is_none());

    // A project that had nothing to track when it was turned on stays on.
    let empty = TempDir::new("tracking-empty");
    start_tracking(&empty, false).unwrap();
    assert!(load_tracking(&empty).unwrap().is_some());
}

/// Intent: a stop that fails part way leaves tracking off, never on with its
/// originals half gone.
#[test]
fn a_stop_that_fails_part_way_leaves_tracking_off() {
    let root = project("tracking-busy-base");
    start_tracking(&root, false).unwrap();
    let _held = busy(&root.join(".research/review/base/notes.md"));

    assert!(stop_tracking(&root).is_err());
    assert!(load_tracking(&root).unwrap().is_none());
}

/// Intent: Track changes left on by the released app in a project of notes
/// alone stays on after the update.
#[test]
fn tracking_left_on_without_a_base_folder_by_an_older_version_stays_on() {
    let root = TempDir::new("tracking-notes-only");
    root.write("notes.md", "# Notes\n");
    root.write(
        ".research/review/review.json",
        "{\n  \"startedAt\": \"2026-12-01T09:00:00+00:00\",\n  \"excluded\": []\n}\n",
    );

    let loaded = load_tracking(&root).unwrap().expect("still on");
    assert_eq!(paths(&loaded), ["notes.md"]);
    assert_eq!(loaded.bases["notes.md"], "# Notes\n");
}
