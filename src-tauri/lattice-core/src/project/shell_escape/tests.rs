//! The two rules: shell escape is let out only for a project the writer
//! turned it on for on this computer, and nothing in the project folder turns
//! it from off to on.
//!
//! Why a bounded check of single steps also covers several apps and restarts:
//! every read-modify-write holds one operating system lock and nothing is kept
//! in memory between them, so any interleaving is one of the orders below. The
//! lock has a test of its own.

use super::*;
use crate::project::test_support::Fixture;
use crate::project::{read_manifest, update_manifest_settings, write_manifest, ManifestSettings};
use std::cell::RefCell;

thread_local! {
    static OWN_FILE: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

/// Tests never touch this computer's answers: each process has a file of its
/// own, and a test that needs an empty one takes its thread's.
pub(super) fn file() -> PathBuf {
    OWN_FILE.with(|own| own.borrow().clone()).unwrap_or_else(|| {
        std::env::temp_dir()
            .join(format!("lattice-test-shell-escape-{}", std::process::id()))
            .join(ANSWERS)
    })
}

fn use_file(path: PathBuf) {
    OWN_FILE.with(|own| *own.borrow_mut() = Some(path));
}

pub(crate) fn allow_shell_escape(root: &Path) {
    record(root, &project_id(root), true).unwrap();
}

fn project_id(root: &Path) -> String {
    read_manifest_as_written(root).unwrap().project_id
}

fn hand_over(app: &str, root: &Path) -> Result<(), String> {
    remember_projects_from_before_update(app, &[root.to_path_buf()])
}

/// What a folder received from someone else, or changed by a pull, says.
fn file_says_on(root: &Path) {
    let mut manifest = read_manifest_as_written(root).unwrap();
    manifest.trusted = true;
    fs::write(root.join(".research/project.json"), serde_json::to_vec(&manifest).unwrap()).unwrap();
}

fn file_says(root: &Path) -> bool {
    read_manifest_as_written(root).unwrap().trusted
}

fn on(root: &Path) -> bool {
    read_manifest(root).unwrap().trusted
}

fn switch_to(root: &Path, trusted: bool) {
    let settings = ManifestSettings {
        trusted: Some(trusted),
        shown_project: Some(project_id(root)),
        ..ManifestSettings::default()
    };
    assert_eq!(update_manifest_settings(root, settings).unwrap().trusted, trusted);
}

/// A scratch project with no answers yet.
fn scene(label: &str) -> Fixture {
    let fixture = Fixture::project(label);
    use_file(fixture.parent.join("support").join(ANSWERS));
    fixture
}

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to.join(".research")).unwrap();
    fs::copy(from.join(".research/project.json"), to.join(".research/project.json")).unwrap();
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Event {
    Read,
    SwitchOn,
    SwitchOff,
    FileOn,
    AppWrites,
    Rename,
    OtherProject,
    ListedAsRecent,
    /// Allow, arriving for the project that was in the folder before.
    LateAnswer,
    LoseAnswers,
}

const EVENTS: [Event; 10] = [
    Event::Read,
    Event::SwitchOn,
    Event::SwitchOff,
    Event::FileOn,
    Event::AppWrites,
    Event::Rename,
    Event::OtherProject,
    Event::ListedAsRecent,
    Event::LateAnswer,
    Event::LoseAnswers,
];

/// What the rules say, kept apart from how the code stores it: an answer per
/// project id of the one folder, and whether it still waits to be opened as a
/// recent project from before the update.
#[derive(Default)]
struct Rules {
    answers: [Option<bool>; 2],
    project: usize,
    file_on: bool,
    listed: bool,
    waiting: bool,
}

impl Rules {
    fn open(&mut self) {
        if std::mem::take(&mut self.waiting) && self.file_on && self.answers[self.project].is_none()
        {
            self.answers[self.project] = Some(true);
        }
    }

    fn apply(&mut self, event: Event) {
        match event {
            Event::Read => self.open(),
            Event::SwitchOn | Event::SwitchOff => {
                self.open();
                self.answers[self.project] = Some(event == Event::SwitchOn);
                self.file_on &= event == Event::SwitchOn;
            }
            Event::FileOn => self.file_on = true,
            Event::AppWrites => {}
            Event::Rename => self.waiting = false,
            Event::OtherProject => self.project = 1 - self.project,
            Event::ListedAsRecent => {
                if !std::mem::replace(&mut self.listed, true) {
                    self.waiting = self.file_on;
                }
            }
            Event::LateAnswer => {}
            // The handover stays spent.
            Event::LoseAnswers => {
                self.answers = [None, None];
                self.waiting = false;
            }
        }
    }
}

fn set_project_id(root: &Path, id: &str) {
    let mut manifest = read_manifest_as_written(root).unwrap();
    manifest.project_id = id.to_string();
    fs::write(root.join(".research/project.json"), serde_json::to_vec(&manifest).unwrap()).unwrap();
}

/// Bounded check: every order of up to four of the ten events on one
/// folder, then a read of it and of a fresh copy of it.
#[test]
fn every_order_of_up_to_four_events_follows_the_rules() {
    let fixture = scene("shell-escape-orders");
    let template = fs::read(fixture.root.join(".research/project.json")).unwrap();
    let mut sequences = vec![Vec::new()];
    let mut from = 0;
    for _ in 0..4 {
        let to = sequences.len();
        for index in from..to {
            for event in EVENTS {
                let mut longer: Vec<Event> = sequences[index].clone();
                longer.push(event);
                sequences.push(longer);
            }
        }
        from = to;
    }
    assert_eq!(sequences.len(), 1 + 10 + 100 + 1000 + 10000);

    for (number, sequence) in sequences.iter().enumerate() {
        let scratch = fixture.parent.join(number.to_string());
        let mut root = scratch.join("paper");
        fs::create_dir_all(root.join(".research")).unwrap();
        fs::write(root.join(".research/project.json"), &template).unwrap();
        set_project_id(&root, "first");
        use_file(scratch.join(ANSWERS));
        let mut rules = Rules::default();
        for (step, event) in sequence.iter().enumerate() {
            match event {
                Event::Read => {
                    on(&root);
                }
                Event::SwitchOn => switch_to(&root, true),
                Event::SwitchOff => switch_to(&root, false),
                Event::FileOn => file_says_on(&root),
                Event::AppWrites => {
                    let mut manifest = read_manifest_as_written(&root).unwrap();
                    manifest.trusted = true;
                    write_manifest(&root, &manifest).unwrap();
                }
                Event::Rename => {
                    let renamed = scratch.join(format!("paper-{step}"));
                    fs::rename(&root, &renamed).unwrap();
                    root = renamed;
                }
                Event::OtherProject => {
                    set_project_id(&root, if rules.project == 0 { "second" } else { "first" })
                }
                Event::ListedAsRecent => hand_over("native", &root).unwrap(),
                Event::LateAnswer => {
                    let other = if rules.project == 0 { "second" } else { "first" };
                    assert!(answer_shell_escape(&root, other, true).is_err(), "{sequence:?}");
                }
                Event::LoseAnswers => {
                    let _ = fs::remove_file(super::file().unwrap());
                }
            }
            rules.apply(*event);
        }
        rules.open();
        let expected = rules.answers[rules.project] == Some(true);
        assert_eq!(on(&root), expected, "{sequence:?}");
        assert_eq!(file_says(&root), rules.file_on, "the file after {sequence:?}");
        assert_eq!(
            shell_escape_question(&root),
            rules.file_on && rules.answers[rules.project].is_none(),
            "the question after {sequence:?}"
        );
        let elsewhere = scratch.join("copy");
        copy(&root, &elsewhere);
        assert!(!on(&elsewhere), "a copy after {sequence:?}");
        fs::remove_dir_all(&scratch).unwrap();
    }
}

#[test]
fn a_received_project_asks_once_and_keeping_it_off_leaves_its_file() {
    let fixture = scene("shell-escape-received");
    let root = &fixture.root;
    file_says_on(root);
    assert!(!on(root));
    assert!(shell_escape_question(root));
    assert!(!answer_shell_escape(root, &project_id(root), false).unwrap().trusted);
    assert!(!shell_escape_question(root));
    assert!(file_says(root));

    assert!(answer_shell_escape(root, &project_id(root), true).unwrap().trusted);
    assert!(on(root));
}

#[test]
fn a_copy_left_where_a_renamed_project_was_starts_off() {
    let fixture = scene("shell-escape-moved");
    let root = &fixture.root;
    switch_to(root, true);
    let renamed = fixture.parent.join("renamed");
    fs::rename(root, &renamed).unwrap();
    assert!(on(&renamed));
    copy(&renamed, root);
    assert!(!on(root));
    assert!(!shell_escape_question(root));
    assert!(on(&renamed));
}

#[test]
fn another_folder_put_where_a_recent_project_was_asks() {
    let fixture = scene("shell-escape-replaced");
    let root = &fixture.root;
    file_says_on(root);
    remember_projects_from_before_update("native", std::slice::from_ref(root)).unwrap();
    let old = fixture.parent.join("old");
    fs::rename(root, &old).unwrap();
    copy(&old, root);
    assert!(!on(root));
    assert!(shell_escape_question(root));
}

#[test]
fn an_unreadable_file_keeps_everything_off_and_is_not_written_over() {
    let fixture = scene("shell-escape-unreadable");
    let root = &fixture.root;
    switch_to(root, true);
    let file = super::file().unwrap();
    fs::write(&file, b"{ not json").unwrap();
    file_says_on(root);
    assert!(!on(root));
    assert!(!shell_escape_question(root));
    assert!(answer_shell_escape(root, &project_id(root), true).is_err());
    assert!(remember_projects_from_before_update("native", &[]).is_err());
    assert_eq!(fs::read(&file).unwrap(), b"{ not json");
    // That handover failed and is spent: a later list is not the one from before.
    fs::remove_file(&file).unwrap();
    hand_over("native", root).unwrap();
    assert!(!on(root));
    assert!(shell_escape_question(root));
}

#[test]
fn only_each_apps_first_list_of_recent_projects_counts() {
    let fixture = scene("shell-escape-listed");
    let root = &fixture.root;
    file_says_on(root);
    remember_projects_from_before_update("native", &[]).unwrap();
    remember_projects_from_before_update("native", std::slice::from_ref(root)).unwrap();
    assert!(shell_escape_question(root));
    remember_projects_from_before_update("classic", std::slice::from_ref(root)).unwrap();
    assert!(!shell_escape_question(root));
    assert!(on(root));
}

#[test]
fn an_answer_about_the_project_that_was_in_the_folder_is_refused() {
    let fixture = scene("shell-escape-replaced-id");
    let root = &fixture.root;
    let shown = project_id(root);
    set_project_id(root, "another");
    file_says_on(root);
    assert!(answer_shell_escape(root, &shown, true).is_err());
    let settings = ManifestSettings {
        trusted: Some(true),
        shown_project: Some(shown),
        ..ManifestSettings::default()
    };
    assert!(update_manifest_settings(root, settings).is_err());
    assert!(!on(root));
}

#[test]
fn answering_one_folder_keeps_the_other_folders_answer() {
    let fixture = scene("shell-escape-overlap");
    let root = &fixture.root;
    let other = fixture.parent.join("other");
    copy(root, &other);
    switch_to(root, true);
    switch_to(&other, false);
    let renamed = fixture.parent.join("renamed");
    fs::rename(root, &renamed).unwrap();
    fs::rename(&other, root).unwrap();
    switch_to(root, true);
    assert!(on(&renamed));
}

#[test]
fn a_listing_from_both_apps_is_spent_by_one_look() {
    let fixture = scene("shell-escape-two-apps");
    let root = &fixture.root;
    file_says_on(root);
    hand_over("native", root).unwrap();
    hand_over("classic", root).unwrap();
    assert!(on(root));
    set_project_id(root, "another");
    assert!(!on(root));
    assert!(shell_escape_question(root));
}

#[test]
fn every_change_to_the_answers_takes_the_operating_systems_lock() {
    let fixture = scene("shell-escape-lock");
    let root = &fixture.root;
    file_says_on(root);
    let lock = super::file().unwrap().with_extension("lock");
    let handover = begin_handover("native", vec![root.clone()]).unwrap().unwrap();
    let another_process = File::options().write(true).open(&lock).unwrap();
    assert!(another_process.try_lock().is_err());
    handover.finish().unwrap();
    another_process.try_lock().unwrap();
    another_process.unlock().unwrap();
    // With the lock out of reach nothing is read as allowed or written.
    fs::remove_file(&lock).unwrap();
    fs::create_dir(&lock).unwrap();
    assert!(!on(root));
    assert!(answer_shell_escape(root, &project_id(root), true).is_err());
    assert!(hand_over("classic", root).is_err());
}

/// Turning it off is this computer's answer first, so a project file that
/// cannot be written does not keep it on; turning it on writes no file.
#[cfg(unix)]
#[test]
fn a_read_only_project_file_cannot_keep_shell_escape_on() {
    use std::os::unix::fs::PermissionsExt;
    let fixture = scene("shell-escape-read-only");
    let root = &fixture.root;
    file_says_on(root);
    let file = root.join(".research/project.json");
    fs::set_permissions(&file, fs::Permissions::from_mode(0o400)).unwrap();
    switch_to(root, true);
    let off = ManifestSettings { trusted: Some(false), ..ManifestSettings::default() };
    let result = update_manifest_settings(root, off);
    fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
    assert!(result.is_err());
    assert!(!on(root));
}

/// A listing that cannot be marked spent could be spent again, on whatever
/// the file says by then, so it allows nothing.
#[cfg(unix)]
#[test]
fn a_listing_that_cannot_be_saved_allows_nothing() {
    use std::os::unix::fs::PermissionsExt;
    let fixture = scene("shell-escape-unsaved");
    let root = &fixture.root;
    file_says_on(root);
    hand_over("native", root).unwrap();
    let support = super::file().unwrap().parent().unwrap().to_path_buf();
    fs::set_permissions(&support, fs::Permissions::from_mode(0o500)).unwrap();
    let allowed = on(root);
    fs::set_permissions(&support, fs::Permissions::from_mode(0o700)).unwrap();
    assert!(!allowed);
}
