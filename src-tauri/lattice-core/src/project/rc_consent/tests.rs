//! The two rules: a project's latexmkrc runs only when its bytes are what the
//! writer allowed on this computer (their Allow, the recent projects from
//! before the question, or their own save over allowed bytes), and nothing in
//! the project folder, and no save, turns not allowed into allowed.
//!
//! As for shell escape, a bounded check of single steps also covers several
//! apps and restarts: every read-modify-write holds one operating system lock
//! and nothing is kept in memory between them. A save is two such steps, its
//! write and the answer following it, so the check splits them too: another
//! app's answer or an outside write can land between.
//!
//! Run on the code that ships rather than as a spec check: the only shared
//! state is the rc file and the answers file, so every order of these steps
//! is few enough to try, where a spec would check a drawing of them.

use super::*;
use crate::project::remember_projects_from_before_update;
use crate::project::shell_escape::tests::{copy, scene, set_project_id, use_file};

const EDITED: &str = "latexmkrc";
const SHADOW: &str = ".latexmkrc";

#[derive(Clone, Copy, Debug)]
enum Event {
    Allow,
    KeepOff,
    OutsideWrite,
    /// From outside, the file latexmk reads first appears or changes.
    OutsideShadow,
    EditorReload,
    WriterSave,
    /// A save that has written the file and not yet moved the answer.
    Writes,
    /// That answer moving, however much happened since.
    Follows,
    Rename,
    OtherProject,
    ListedAsRecent,
}

const EVENTS: [Event; 11] = [
    Event::Allow,
    Event::KeepOff,
    Event::OutsideWrite,
    Event::OutsideShadow,
    Event::EditorReload,
    Event::WriterSave,
    Event::Writes,
    Event::Follows,
    Event::Rename,
    Event::OtherProject,
    Event::ListedAsRecent,
];

/// What the rules say, in the texts themselves rather than how they are kept.
struct Rules {
    answers: [Option<(bool, String)>; 2],
    project: usize,
    edited: String,
    shadow: Option<String>,
    listed: bool,
}

impl Rules {
    fn read(&self) -> &str {
        self.shadow.as_deref().unwrap_or(&self.edited)
    }

    fn runs(&self) -> bool {
        matches!(&self.answers[self.project], Some((true, text)) if text == self.read())
    }

    /// An answer about the bytes a save replaced is about the bytes it
    /// wrote, in the project the save was made in. One given since about
    /// other bytes stands.
    fn follow(&mut self, saved_in: usize, before: &str, after: String) {
        if let Some((_, text)) = &mut self.answers[saved_in] {
            if text == before {
                *text = after;
            }
        }
    }

    fn answered_these(&self) -> bool {
        matches!(&self.answers[self.project], Some((_, text)) if text == self.read())
    }
}

const IDS: [&str; 2] = ["first", "second"];

fn text(path: &Path) -> String {
    fs::read_to_string(path).unwrap()
}

#[test]
fn every_order_of_up_to_four_events_follows_the_rules() {
    let fixture = scene("latexmkrc-orders");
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
    assert_eq!(sequences.len(), 1 + 11 + 121 + 1331 + 14641);

    for (number, sequence) in sequences.iter().enumerate() {
        let scratch = fixture.parent.join(number.to_string());
        let mut root = scratch.join("paper");
        fs::create_dir_all(root.join(".research")).unwrap();
        fs::write(root.join(".research/project.json"), &template).unwrap();
        set_project_id(&root, IDS[0]);
        fs::write(root.join(EDITED), "# one\n").unwrap();
        use_file(scratch.join("shell-escape.json"));
        let mut rules = Rules {
            answers: [None, None],
            project: 0,
            edited: "# one\n".to_string(),
            shadow: None,
            listed: false,
        };
        // What the editor's buffer grew from.
        let mut base = rules.edited.clone();
        // The save between its two steps: what it replaced and wrote, and the
        // app's own record of the move still owed.
        let mut owed: Option<(usize, String, String, Follow)> = None;
        for (step, event) in sequence.iter().enumerate() {
            match event {
                Event::Allow | Event::KeepOff => {
                    let allow = matches!(event, Event::Allow);
                    let version = sha256_hex(rules.read());
                    answer_latexmkrc(&root, IDS[rules.project], &version, allow).unwrap();
                    rules.answers[rules.project] = Some((allow, rules.read().to_string()));
                }
                Event::OutsideWrite => {
                    rules.edited = format!("# outside {step}\n");
                    fs::write(root.join(EDITED), &rules.edited).unwrap();
                }
                Event::OutsideShadow => {
                    rules.shadow = Some(format!("# shadow {step}\n"));
                    fs::write(root.join(SHADOW), format!("# shadow {step}\n")).unwrap();
                }
                Event::EditorReload => base = rules.edited.clone(),
                Event::WriterSave | Event::Writes => {
                    let content = format!("{base}# typed {step}\n");
                    let untouched = base == rules.edited;
                    let (saved, follow) =
                        save_typed(&root, EDITED.to_string(), content.clone(), Some(base.clone()))
                            .unwrap();
                    let replaced = std::mem::replace(&mut base, saved.content.clone());
                    rules.edited = text(&root.join(EDITED));
                    if untouched {
                        assert_eq!(saved.content, content, "{sequence:?}");
                    }
                    // Only a save of the file latexmk reads, over the bytes
                    // the buffer grew from, has an answer to move.
                    let moves = untouched && rules.shadow.is_none();
                    let pending =
                        follow.map(|follow| (rules.project, replaced, content.clone(), follow));
                    assert_eq!(pending.is_some(), moves, "{sequence:?}");
                    if matches!(event, Event::Writes) {
                        owed = pending.or(owed);
                    } else if let Some((project, before, after, follow)) = pending {
                        follow.apply(&root).unwrap();
                        rules.follow(project, &before, after);
                    }
                }
                Event::Follows => {
                    if let Some((project, before, after, follow)) = owed.take() {
                        follow.apply(&root).unwrap();
                        rules.follow(project, &before, after);
                    }
                }
                Event::Rename => {
                    let renamed = scratch.join(format!("paper-{step}"));
                    fs::rename(&root, &renamed).unwrap();
                    root = renamed;
                }
                Event::OtherProject => {
                    rules.project = 1 - rules.project;
                    set_project_id(&root, IDS[rules.project]);
                }
                Event::ListedAsRecent => {
                    remember_projects_from_before_update("native", std::slice::from_ref(&root))
                        .unwrap();
                    let first = !std::mem::replace(&mut rules.listed, true);
                    if first && rules.answers[rules.project].is_none() {
                        rules.answers[rules.project] = Some((true, rules.read().to_string()));
                    }
                }
            }
        }
        assert_eq!(runs_latexmkrc(&root), rules.runs(), "{sequence:?}");
        match project_rc(&root, &root) {
            ProjectRc::Run(snapshot) => {
                assert!(rules.runs(), "{sequence:?}");
                assert_eq!(text(&snapshot), rules.read(), "{sequence:?}");
            }
            ProjectRc::LeftOut(refusal) => {
                assert!(!rules.runs(), "{sequence:?}");
                assert_eq!(
                    refusal.unanswered,
                    !rules.answered_these(),
                    "the question after {sequence:?}"
                );
            }
            _ => panic!("no decision after {sequence:?}"),
        }
        // A copy of the project is asked again, while a build's own scratch
        // copy of it reads the file only as allowed.
        let elsewhere = scratch.join("copy");
        copy(&root, &elsewhere);
        fs::write(elsewhere.join(EDITED), &rules.edited).unwrap();
        if let Some(shadow) = &rules.shadow {
            fs::write(elsewhere.join(SHADOW), shadow).unwrap();
        }
        assert!(!runs_latexmkrc(&elsewhere), "a copy after {sequence:?}");
        assert_eq!(
            project_rc(&root, &elsewhere).runs(),
            rules.runs(),
            "a build's copy after {sequence:?}"
        );
        fs::write(elsewhere.join(SHADOW), "# only in the copy\n").unwrap();
        assert!(!project_rc(&root, &elsewhere).runs(), "{sequence:?}");
        fs::remove_dir_all(&scratch).unwrap();
    }
}

#[test]
fn an_answer_about_bytes_or_a_project_no_longer_there_is_refused() {
    let fixture = scene("latexmkrc-late");
    let root = &fixture.root;
    fs::write(root.join(EDITED), "# shown\n").unwrap();
    let ProjectRc::LeftOut(shown) = project_rc(root, root) else { panic!("it ran unanswered") };
    assert_eq!((shown.file, shown.unanswered), (EDITED, true));
    let project_id = read_manifest_as_written(root).unwrap().project_id;
    fs::write(root.join(EDITED), "# swapped\n").unwrap();
    assert!(answer_latexmkrc(root, &project_id, &shown.version, true).is_err());
    fs::write(root.join(EDITED), "# shown\n").unwrap();
    set_project_id(root, "another");
    assert!(answer_latexmkrc(root, &project_id, &shown.version, true).is_err());
    assert!(!runs_latexmkrc(root));
}

/// A computer that ran the version with only shell escape answers has spent
/// that handover; its recent projects' rc files were still running.
#[test]
fn recent_projects_keep_their_latexmkrc_after_shell_escape_was_handed_over() {
    let fixture = scene("latexmkrc-handover");
    let root = &fixture.root;
    let file = shell_escape::file().unwrap();
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file.with_file_name("shell-escape-handover-native"), "").unwrap();
    fs::write(root.join(SHADOW), "# mine\n").unwrap();
    remember_projects_from_before_update("native", std::slice::from_ref(root)).unwrap();
    assert!(runs_latexmkrc(root));
}

/// The review's rule: the copy latexmk reads is one run's own and goes with
/// it, leaving another run's in place.
#[test]
fn each_run_reads_a_copy_of_its_own_and_takes_it_away() {
    let fixture = scene("latexmkrc-copies");
    let root = &fixture.root;
    fs::write(root.join(EDITED), "# mine\n").unwrap();
    allow_latexmkrc(root);
    let runs = (project_rc(root, root), project_rc(root, root));
    let (ProjectRc::Run(first), ProjectRc::Run(second)) = &runs else { panic!("not allowed") };
    let (first, second) = (first.to_path_buf(), second.to_path_buf());
    assert_ne!(first, second);
    drop(runs.0);
    assert!(!first.exists() && second.is_file());
    drop(runs.1);
    assert!(!second.exists());
}
