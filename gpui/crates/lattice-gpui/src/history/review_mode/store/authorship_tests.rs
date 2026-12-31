//! Who track changes says wrote what, on the real store over a scratch project
//! written through the real write entry. The rule under test: each write names
//! its writer, and only a write made around the entry is told by the Agent's
//! turn.

#![allow(clippy::disallowed_methods)] // std writes here are the other programs'.

use std::{fs, path::PathBuf, time::Instant};

use gpui::TestAppContext;
use lattice_core::project::Author;
use lattice_editor::write::{Permit, disk, permit};

use super::*;

/// One paragraph for each of three writers.
const BASE: &str = "alpha end\n\nbravo end\n\ncharlie end\n";
const SLOTS: [(&str, &str); 3] = [("alpha", "ONE"), ("bravo", "TWO"), ("charlie", "THREE")];

struct Project {
    _folder: tempfile::TempDir,
    root: PathBuf,
    store: Entity<ReviewModes>,
}

/// Who makes a write.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Who {
    /// A command of the person writing.
    Command,
    Agent,
    Client,
    /// Another program.
    External,
}

impl Who {
    /// Whom the change is to be signed with: the user's ask is that a write
    /// through the entry keeps its writer whatever the Agent is doing.
    fn signs(self, turn: bool) -> Author {
        match self {
            Who::Command => Author::You,
            Who::Agent => Author::Agent,
            Who::Client => Author::Client("helper".into()),
            Who::External if turn => Author::Agent,
            Who::External => Author::Outside,
        }
    }
}

/// A project holding `files`, each [`BASE`], with changes tracked.
fn project(files: &[String], automatic: bool, cx: &mut TestAppContext) -> Project {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let root = folder.path().canonicalize().expect("its own name");
    for file in files {
        fs::write(root.join(file), BASE).expect("a file");
    }
    let store = cx.update(store);
    store.update(cx, |store, cx| {
        // The setting that goes with marking only the Agent's changes: without
        // it, a project with nothing waiting stops being tracked.
        store.marking = automatic;
        store.start(&root, automatic, cx)
    });
    cx.run_until_parked();
    Project {
        _folder: folder,
        root,
        store,
    }
}

fn one(cx: &mut TestAppContext) -> Project {
    project(&["main.tex".into()], false, cx)
}

impl Project {
    fn disk(&self, path: &str) -> String {
        fs::read_to_string(self.root.join(path)).expect("the file")
    }

    fn write(&self, path: &str, who: Who, text: &str, cx: &mut TestAppContext) {
        let permit = match who {
            Who::Command => cx
                .update(|cx| permit(&self.root, |_| true, cx))
                .expect("nothing is drafted"),
            Who::Agent => Permit::agent(),
            Who::Client => Permit::client("helper"),
            Who::External => {
                fs::write(self.root.join(path), text).expect("a write");
                return;
            }
        };
        disk::write_text(&permit, &self.root, path, text).expect("a write");
    }

    /// The watcher reports `path`, with the Agent's turn running or not.
    fn hear(&self, path: &str, turn: bool, cx: &mut TestAppContext) {
        self.store.update(cx, |store, cx| {
            if turn {
                store.turn_ended.insert(self.root.clone(), Instant::now());
            } else {
                store.turn_ended.remove(&self.root);
            }
            store.reconcile(&self.root, Some(vec![path.to_string()]), cx);
        });
        cx.run_until_parked();
    }

    fn see(&self, text: &str, source: Source, cx: &mut TestAppContext) {
        self.store.update(cx, |store, cx| {
            store.observe(&self.root, "main.tex", text, source, cx)
        });
        cx.run_until_parked();
    }

    /// Who wrote `word` of `path`.
    fn who(&self, path: &str, word: &str, cx: &mut TestAppContext) -> Vec<Author> {
        self.store.read_with(cx, |store, _| {
            let seen = &store.authorship(&self.root, path).expect("a change").seen;
            let at = seen.find(word).expect("the word");
            store.authors(&self.root, path, at, at + word.len())
        })
    }

    fn change(&self, path: &str, cx: &mut TestAppContext) -> Option<Change> {
        self.store
            .read_with(cx, |store, _| store.change(&self.root, path))
    }
}

/// `text` with `mark` written into the paragraph that starts with `word`.
fn marked(text: &str, word: &str, mark: &str) -> String {
    text.replacen(&format!("{word} "), &format!("{word} {mark} "), 1)
}

/// Every sequence of up to three writes by the four writers, each in its own
/// paragraph, with the Agent's turn off or on, read after each write or once
/// after all of them.
#[gpui::test]
fn every_write_order_is_signed_by_its_writers(cx: &mut TestAppContext) {
    const WHO: [Who; 4] = [Who::Command, Who::Agent, Who::Client, Who::External];
    let mut orders: Vec<Vec<Who>> = vec![Vec::new()];
    let mut all = Vec::new();
    for _ in SLOTS {
        orders = orders
            .iter()
            .flat_map(|order| WHO.map(|who| order.iter().copied().chain([who]).collect::<Vec<_>>()))
            .collect();
        all.extend(orders.clone());
    }
    let cases: Vec<(Vec<Who>, bool, bool)> = all
        .iter()
        .flat_map(|order| {
            [(false, false), (false, true), (true, false), (true, true)]
                .map(|(turn, once)| (order.clone(), turn, once))
        })
        .collect();
    assert_eq!(cases.len(), 336);
    let files: Vec<String> = (0..cases.len()).map(|n| format!("case{n}.tex")).collect();
    let project = project(&files, false, cx);
    for ((order, turn, once), file) in cases.iter().zip(&files) {
        for (who, (word, mark)) in order.iter().zip(SLOTS) {
            let text = marked(&project.disk(file), word, mark);
            project.write(file, *who, &text, cx);
            if !once {
                project.hear(file, *turn, cx);
            }
        }
        if *once {
            project.hear(file, *turn, cx);
        }
        for (who, (_, mark)) in order.iter().zip(SLOTS) {
            assert_eq!(
                project.who(file, mark, cx),
                [who.signs(*turn)],
                "{mark} of {order:?}, turn {turn}, read once {once}"
            );
        }
    }
}

/// An Agent's write merged under the person's unsaved typing: each keeps their
/// own words, though the merged text is neither side of the write.
#[gpui::test]
fn a_write_merged_under_unsaved_typing_keeps_both_names(cx: &mut TestAppContext) {
    let project = one(cx);
    let typed = marked(BASE, "alpha", "TYPED");
    project.see(&typed, Source::Typed, cx);
    let written = marked(BASE, "bravo", "TWO");
    project.write("main.tex", Who::Agent, &written, cx);
    project.see(&marked(&typed, "bravo", "TWO"), Source::Disk, cx);
    assert_eq!(project.who("main.tex", "TYPED", cx), [Author::You]);
    assert_eq!(project.who("main.tex", "TWO", cx), [Author::Agent]);
}

#[gpui::test]
fn undo_and_redo_give_a_write_its_writer_back(cx: &mut TestAppContext) {
    let project = one(cx);
    let written = marked(BASE, "alpha", "ONE");
    project.write("main.tex", Who::Agent, &written, cx);
    project.hear("main.tex", false, cx);
    project.see(BASE, Source::Undone, cx);
    assert_eq!(project.change("main.tex", cx), None);
    project.see(&written, Source::Undone, cx);
    assert_eq!(project.who("main.tex", "ONE", cx), [Author::Agent]);
}

#[gpui::test]
fn a_sync_is_nobodys_change_and_leaves_the_agents(cx: &mut TestAppContext) {
    let project = one(cx);
    let agent = marked(BASE, "alpha", "ONE");
    project.write("main.tex", Who::Agent, &agent, cx);
    project.hear("main.tex", false, cx);
    let synced = marked(&agent, "charlie", "THEIRS");
    fs::write(project.root.join("main.tex"), &synced).expect("the sync writes");
    project.store.update(cx, |store, cx| {
        store.advance(&project.root, "main.tex", &agent, &synced, cx)
    });
    cx.run_until_parked();
    assert_eq!(project.who("main.tex", "ONE", cx), [Author::Agent]);
    let base = project
        .store
        .read_with(cx, |store, _| store.base_for(&project.root, "main.tex"));
    assert_eq!(base, Some(marked(BASE, "charlie", "THEIRS")));
}

/// A board's or Markdown page's typing used to be the Agent's while its turn
/// ran; only its page tools' edits are.
#[gpui::test]
fn page_edits_are_the_persons_unless_a_tool_made_them(cx: &mut TestAppContext) {
    let project = one(cx);
    let typed = marked(BASE, "alpha", "ONE");
    project.store.update(cx, |store, _| {
        store
            .turn_ended
            .insert(project.root.clone(), Instant::now());
    });
    project.see(&typed, Source::Page, cx);
    assert_eq!(project.who("main.tex", "ONE", cx), [Author::You]);
    let ticket = project.store.update(cx, |store, _| {
        store.expect(&project.root, "main.tex", Author::Agent)
    });
    project.see(&marked(&typed, "bravo", "TWO"), Source::Page, cx);
    project
        .store
        .update(cx, |store, cx| store.expect_ended(ticket, true, cx));
    assert_eq!(project.who("main.tex", "TWO", cx), [Author::Agent]);
    assert_eq!(project.who("main.tex", "ONE", cx), [Author::You]);
}

#[gpui::test]
fn a_deletion_is_signed_by_who_deleted(cx: &mut TestAppContext) {
    let files = ["mine.tex".to_string(), "theirs.tex".to_string()];
    let project = project(&files, false, cx);
    // Deleting goes through the project's manifest.
    lattice_core::project::open(&project.root).expect("a project");
    let command = cx
        .update(|cx| permit(&project.root, |_| true, cx))
        .expect("nothing is drafted");
    disk::delete_entry(&command, &project.root, "mine.tex").expect("a deletion");
    project.hear("mine.tex", true, cx);
    fs::remove_file(project.root.join("theirs.tex")).expect("a deletion");
    project.hear("theirs.tex", false, cx);
    let who = |path: &str, cx: &mut TestAppContext| {
        project
            .store
            .read_with(cx, |store, _| store.file_authors(&project.root, path))
    };
    assert_eq!(who("mine.tex", cx), [Author::You]);
    assert_eq!(who("theirs.tex", cx), [Author::Outside]);
}

/// With only the Agent's changes marked, the person's own command is part of
/// what they review against, as their typing is.
#[gpui::test]
fn marking_only_the_agent_takes_the_persons_command_as_read(cx: &mut TestAppContext) {
    let project = project(&["main.tex".into()], true, cx);
    let mine = marked(BASE, "alpha", "ONE");
    project.write("main.tex", Who::Command, &mine, cx);
    project.hear("main.tex", false, cx);
    assert_eq!(project.change("main.tex", cx), None);
    let base = project
        .store
        .read_with(cx, |store, _| store.base_for(&project.root, "main.tex"));
    assert_eq!(base.as_deref(), Some(mine.as_str()));
    project.write("main.tex", Who::Agent, &marked(&mine, "bravo", "TWO"), cx);
    project.hear("main.tex", false, cx);
    assert_eq!(project.change("main.tex", cx), Some(Change::Edited));
    assert_eq!(project.who("main.tex", "TWO", cx), [Author::Agent]);
}
