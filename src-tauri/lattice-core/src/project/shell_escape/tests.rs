//! The two rules: shell escape is let out only for a project the writer
//! turned it on for on this computer, and nothing in the project folder turns
//! it from off to on.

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
    record(root, &read_manifest_as_written(root).unwrap().project_id, true).unwrap();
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
    let settings = ManifestSettings { trusted: Some(trusted), ..ManifestSettings::default() };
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
}

const EVENTS: [Event; 8] = [
    Event::Read,
    Event::SwitchOn,
    Event::SwitchOff,
    Event::FileOn,
    Event::AppWrites,
    Event::Rename,
    Event::OtherProject,
    Event::ListedAsRecent,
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
                    self.waiting = true;
                }
            }
        }
    }
}

fn set_project_id(root: &Path, id: &str) {
    let mut manifest = read_manifest_as_written(root).unwrap();
    manifest.project_id = id.to_string();
    fs::write(root.join(".research/project.json"), serde_json::to_vec(&manifest).unwrap()).unwrap();
}

/// Bounded check: every order of up to four of the eight events on one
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
    assert_eq!(sequences.len(), 1 + 8 + 64 + 512 + 4096);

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
                Event::ListedAsRecent => {
                    remember_projects_from_before_update("native", std::slice::from_ref(&root))
                        .unwrap()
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
    assert!(!answer_shell_escape(root, false).unwrap().trusted);
    assert!(!shell_escape_question(root));
    assert!(file_says(root));

    assert!(answer_shell_escape(root, true).unwrap().trusted);
    assert!(on(root));
}

#[test]
fn a_copy_left_where_a_renamed_project_was_asks_again() {
    let fixture = scene("shell-escape-moved");
    let root = &fixture.root;
    switch_to(root, true);
    let renamed = fixture.parent.join("renamed");
    fs::rename(root, &renamed).unwrap();
    assert!(on(&renamed));
    copy(&renamed, root);
    assert!(!on(root));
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
    assert!(answer_shell_escape(root, true).is_err());
    assert!(remember_projects_from_before_update("native", &[]).is_err());
    assert_eq!(fs::read(&file).unwrap(), b"{ not json");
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
