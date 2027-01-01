//! Who track changes says wrote what, on the real store over a scratch project
//! written through the real write entry. The rule under test: each write names
//! its writer, and only a write made around the entry is told by the Agent's
//! turn.

#![allow(clippy::disallowed_methods)] // std writes here are the other programs'.

use std::{fs, path::PathBuf, time::Instant};

use gpui::{AppContext as _, TestAppContext};
use language::Buffer;
use lattice_core::{project::Author, signed_writes};
use lattice_editor::write::{
    Permit, ReadOnly, disk, permit, permit_export, permit_text_copy, set_read_only,
};

use super::*;
use crate::editor_panel::edit_source;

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
    project_of(files, BASE, automatic, cx)
}

/// [`project`], with what the files hold when tracking starts.
fn project_of(files: &[String], base: &str, automatic: bool, cx: &mut TestAppContext) -> Project {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let root = folder.path().canonicalize().expect("its own name");
    for file in files {
        fs::write(root.join(file), base).expect("a file");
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

    /// A read of `path` begun at `mark` gave `text`.
    fn deliver(&self, path: &str, text: &str, mark: u64, cx: &mut TestAppContext) {
        self.store.update(cx, |store, cx| {
            store.observe_disk(&self.root, path, text, mark, cx)
        });
        cx.run_until_parked();
    }

    /// The page's change, made by `by`'s tool call or the person.
    fn page(&self, text: &str, by: Option<Author>, cx: &mut TestAppContext) {
        self.store.update(cx, |store, cx| {
            store.observe_edit(&self.root, "main.tex", text, Source::Page, None, by, cx)
        });
        cx.run_until_parked();
    }

    fn base(&self, cx: &mut TestAppContext) -> Option<String> {
        self.store
            .read_with(cx, |store, _| store.base_for(&self.root, "main.tex"))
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

/// A step of [`every_interleaving_signs_only_what_its_writer_wrote`].
#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    Write(Who),
    /// A read of the file starts and gets what it holds.
    Read,
    /// The oldest read reaches track changes.
    Deliver,
}

/// Every order of up to five writes, reads and deliveries: another program's
/// words are never the person's or the Agent's, and an entry write's words are
/// its writer's, however late the read of them arrives. Each write replaces
/// the same word of its own paragraph, so nothing can be told by what it says.
#[gpui::test]
fn every_interleaving_signs_only_what_its_writer_wrote(cx: &mut TestAppContext) {
    const STEPS: [Step; 5] = [
        Step::Write(Who::Command),
        Step::Write(Who::Agent),
        Step::Write(Who::External),
        Step::Read,
        Step::Deliver,
    ];
    let mut orders: Vec<Vec<Step>> = vec![Vec::new()];
    let mut cases = Vec::new();
    for _ in 0..5 {
        let mut longer = Vec::new();
        for order in &orders {
            let reading = order.iter().filter(|step| **step == Step::Read).count()
                > order.iter().filter(|step| **step == Step::Deliver).count();
            let writes = writers(order).len();
            for step in STEPS {
                let possible = match step {
                    Step::Write(_) => writes < 3,
                    Step::Read => !reading,
                    Step::Deliver => reading,
                };
                if possible {
                    longer.push(order.iter().copied().chain([step]).collect::<Vec<_>>());
                }
            }
        }
        orders = longer;
        cases.extend(
            orders
                .iter()
                .filter(|order| !writers(order).is_empty() && order.contains(&Step::Read))
                .cloned(),
        );
    }
    assert_eq!(cases.len(), 591);
    let files: Vec<String> = (0..cases.len()).map(|n| format!("case{n}.tex")).collect();
    let paragraphs: String = (0..3).map(|n| format!("p{n} old end\n\n")).collect();
    let project = project_of(&files, &paragraphs, false, cx);
    for (order, file) in cases.iter().zip(&files) {
        let mut written = 0;
        let mut read = None;
        for step in order
            .iter()
            .chain(&[Step::Deliver, Step::Read, Step::Deliver])
        {
            match step {
                Step::Write(who) => {
                    let text = project.disk(file).replace(
                        &format!("p{written} old"),
                        &format!("p{written} W{written}"),
                    );
                    project.write(file, *who, &text, cx);
                    written += 1;
                }
                Step::Read => read = Some((signed_writes::mark(), project.disk(file))),
                Step::Deliver => {
                    if let Some((mark, text)) = read.take() {
                        project.deliver(file, &text, mark, cx);
                    }
                }
            }
        }
        for (n, who) in writers(order).iter().enumerate() {
            assert_eq!(
                project.who(file, &format!("W{n}"), cx),
                [who.signs(false)],
                "W{n} of {order:?}"
            );
        }
    }
}

fn writers(order: &[Step]) -> Vec<Who> {
    order
        .iter()
        .filter_map(|step| match step {
            Step::Write(who) => Some(*who),
            _ => None,
        })
        .collect()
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
    let mark = signed_writes::mark();
    project.deliver("main.tex", &marked(&typed, "bravo", "TWO"), mark, cx);
    assert_eq!(project.who("main.tex", "TYPED", cx), [Author::You]);
    assert_eq!(project.who("main.tex", "TWO", cx), [Author::Agent]);
}

/// One or two writes land while a save holds unsaved typing, each before or
/// after the save takes its mark, and the save merges them. Each writer keeps
/// their own words, the typing stays the person's, and another program's words
/// are never the person's.
#[gpui::test]
fn every_write_a_save_merges_is_signed_by_its_writer(cx: &mut TestAppContext) {
    const WHO: [Who; 4] = [Who::Command, Who::Agent, Who::Client, Who::External];
    const PLACES: [(&str, &str); 2] = [("bravo", "TWO"), ("charlie", "THREE")];
    let orders = WHO.map(|first| vec![first]).into_iter().chain(
        WHO.iter()
            .flat_map(|first| WHO.map(|second| vec![*first, second])),
    );
    let mut cases = Vec::new();
    for order in orders {
        for before_mark in 0..=order.len() {
            // Not reached: another program writing over a signed write, both
            // between the mark and the save's read, leaves nothing to tell the
            // first by.
            if before_mark == 0
                && matches!(order[..], [first, Who::External] if first != Who::External)
            {
                continue;
            }
            cases.extend([false, true].map(|turn| (order.clone(), before_mark, turn)));
        }
    }
    assert_eq!(cases.len(), 106);
    let files: Vec<String> = (0..cases.len()).map(|n| format!("case{n}.tex")).collect();
    let project = project(&files, false, cx);
    for ((order, before_mark, turn), file) in cases.iter().zip(&files) {
        let typed = marked(BASE, "alpha", "TYPED");
        project.store.update(cx, |store, cx| {
            store.observe(&project.root, file, &typed, Source::Typed, cx)
        });
        let write = |n: usize, cx: &mut TestAppContext| {
            let (word, mark) = PLACES[n];
            let text = marked(&project.disk(file), word, mark);
            project.write(file, order[n], &text, cx);
        };
        (0..*before_mark).for_each(|n| write(n, cx));
        let mark = signed_writes::mark();
        (*before_mark..order.len()).for_each(|n| write(n, cx));
        let saved = disk::apply_editor_transaction(
            &Permit::kept(),
            &project.root,
            file.clone(),
            typed,
            Some(BASE.into()),
            None,
        )
        .expect("a save");
        let over = saved.merged_over.expect("a merge");
        project.store.update(cx, |store, cx| {
            if *turn {
                store
                    .turn_ended
                    .insert(project.root.clone(), Instant::now());
            } else {
                store.turn_ended.remove(&project.root);
            }
            store.observe_merge(&project.root, file, &saved.content, &over, mark, cx)
        });
        cx.run_until_parked();
        let case = format!("{order:?}, {before_mark} before the mark, turn {turn}");
        assert_eq!(project.who(file, "TYPED", cx), [Author::You], "{case}");
        for (who, (_, mark)) in order.iter().zip(PLACES) {
            assert_eq!(project.who(file, mark, cx), [who.signs(*turn)], "{case}");
        }
    }
}

/// The person takes the Agent's words out and types their own, then undoes and
/// redoes in the buffer, the last redo included: each text is signed by how the
/// editor itself tells typing from undoing.
#[gpui::test]
fn undo_and_redo_give_a_write_its_writer_back(cx: &mut TestAppContext) {
    let project = one(cx);
    let written = marked(BASE, "alpha", "ONE");
    project.write("main.tex", Who::Agent, &written, cx);
    project.hear("main.tex", false, cx);
    let buffer = cx.new(|cx| Buffer::local(written.clone(), cx));
    let change = |cx: &mut TestAppContext, edit: &dyn Fn(&mut Buffer, &mut Context<Buffer>)| {
        let (text, source) = buffer.update(cx, |buffer, cx| {
            buffer.finalize_last_transaction();
            edit(buffer, cx);
            buffer.finalize_last_transaction();
            (buffer.text(), edit_source(false, buffer))
        });
        project.see(&text, source, cx);
    };
    let at = written.find("ONE ").expect("the word");
    change(cx, &|buffer, cx| {
        buffer.edit([(at..at + 4, "MINE ")], None, cx);
    });
    // Typing over another's words keeps both names on what replaced them.
    let both = [Author::You, Author::Agent];
    assert_eq!(project.who("main.tex", "MINE", cx), both);
    for _ in 0..2 {
        change(cx, &|buffer, cx| {
            buffer.undo(cx);
        });
        assert_eq!(project.who("main.tex", "ONE", cx), [Author::Agent]);
        change(cx, &|buffer, cx| {
            buffer.redo(cx);
        });
        assert_eq!(project.who("main.tex", "MINE", cx), both);
    }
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

/// A board's or sheet's own typing is the person's even while the Agent's turn
/// runs; only what a tool call wrote is the Agent's, however the two follow
/// one another.
#[gpui::test]
fn page_edits_are_the_persons_unless_a_tool_made_them(cx: &mut TestAppContext) {
    let project = one(cx);
    project.store.update(cx, |store, _| {
        store
            .turn_ended
            .insert(project.root.clone(), Instant::now());
    });
    let first = marked(BASE, "alpha", "ONE");
    project.page(&first, None, cx);
    let tool = marked(&first, "bravo", "TWO");
    project.page(&tool, Some(Author::Agent), cx);
    project.page(&marked(&tool, "charlie", "THREE"), None, cx);
    assert_eq!(project.who("main.tex", "ONE", cx), [Author::You]);
    assert_eq!(project.who("main.tex", "TWO", cx), [Author::Agent]);
    assert_eq!(project.who("main.tex", "THREE", cx), [Author::You]);
}

#[gpui::test]
fn a_deletion_is_signed_by_who_deleted(cx: &mut TestAppContext) {
    let files = ["mine.tex", "theirs.tex", "during.tex"].map(String::from);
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
    // Nothing names who removed a file behind the entry: as for a write, it is
    // the Agent's while its turn runs, and never the person's.
    fs::remove_file(project.root.join("during.tex")).expect("a deletion");
    project.hear("during.tex", true, cx);
    assert_eq!(who("during.tex", cx), [Author::Agent]);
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

/// With only the Agent's changes marked, one read holding a command, an
/// Agent's write and another program's takes just the command into what is
/// reviewed against, which is also what rejecting the rest gives back.
#[gpui::test]
fn one_read_of_mixed_writers_accepts_only_the_persons(cx: &mut TestAppContext) {
    let project = project(&["main.tex".into()], true, cx);
    let mine = marked(BASE, "alpha", "ONE");
    project.write("main.tex", Who::Command, &mine, cx);
    let agent = marked(&mine, "bravo", "TWO");
    project.write("main.tex", Who::Agent, &agent, cx);
    let theirs = marked(&agent, "charlie", "THREE");
    project.write("main.tex", Who::External, &theirs, cx);
    project.hear("main.tex", false, cx);
    assert_eq!(project.base(cx), Some(mine));
    assert_eq!(project.who("main.tex", "TWO", cx), [Author::Agent]);
    assert_eq!(project.who("main.tex", "THREE", cx), [Author::Outside]);
}

/// A copy saved without an extension lands under `.txt`, and is signed there.
#[gpui::test]
fn a_saved_copy_is_signed_under_the_name_it_lands_in(cx: &mut TestAppContext) {
    let project = one(cx);
    disk::save_text_copy(
        &Permit::agent(),
        &project.root.join("notes"),
        b"kept words\n",
    )
    .expect("a copy");
    project.hear("notes.txt", false, cx);
    let who = project.store.read_with(cx, |store, _| {
        store.file_authors(&project.root, "notes.txt")
    });
    assert_eq!(who, [Author::Agent]);
}

#[gpui::test]
fn removing_an_unused_image_is_signed(cx: &mut TestAppContext) {
    let project = project(&["plot.svg".to_string()], false, cx);
    lattice_core::project::open(&project.root).expect("a project");
    let command = cx
        .update(|cx| permit(&project.root, |_| true, cx))
        .expect("nothing is drafted");
    let removal = disk::remove_unused_images(
        &command,
        &project.root,
        &["plot.svg".to_string()],
        &[],
        lattice_core::project::EditorImageDestination::Delete,
    )
    .expect("a removal");
    assert_eq!(removal.removed, ["plot.svg"]);
    project.hear("plot.svg", true, cx);
    let who = project
        .store
        .read_with(cx, |store, _| store.file_authors(&project.root, "plot.svg"));
    assert_eq!(who, [Author::You]);
}

/// Deleted and made again through the entry, then removed by another program
/// before any read: the removal is not the person's.
#[gpui::test]
fn a_removal_after_a_recreated_file_is_its_removers(cx: &mut TestAppContext) {
    let project = one(cx);
    lattice_core::project::open(&project.root).expect("a project");
    let command = cx
        .update(|cx| permit(&project.root, |_| true, cx))
        .expect("nothing is drafted");
    disk::delete_entry(&command, &project.root, "main.tex").expect("a deletion");
    project.write("main.tex", Who::Command, BASE, cx);
    fs::remove_file(project.root.join("main.tex")).expect("a deletion");
    project.hear("main.tex", false, cx);
    let who = project
        .store
        .read_with(cx, |store, _| store.file_authors(&project.root, "main.tex"));
    assert_eq!(who, [Author::Outside]);
}

/// A version brought in drops the names of what was read, not of a write made
/// since.
#[gpui::test]
fn a_version_brought_in_keeps_a_later_writes_name(cx: &mut TestAppContext) {
    let project = one(cx);
    let mark = signed_writes::mark();
    project.write("main.tex", Who::Command, &marked(BASE, "alpha", "ONE"), cx);
    project.store.update(cx, |store, cx| {
        store.take_version(&project.root, "main.tex", BASE, mark, cx)
    });
    cx.run_until_parked();
    project.hear("main.tex", true, cx);
    assert_eq!(project.who("main.tex", "ONE", cx), [Author::You]);
}

/// A name typed without its extension is asked as the file it becomes.
#[gpui::test]
fn a_copy_cannot_replace_a_read_only_file_by_leaving_its_extension_off(cx: &mut TestAppContext) {
    let project = one(cx);
    let root = &project.root;
    let held = [root.join("notes.txt"), root.join("page.html")];
    for file in &held {
        fs::write(file, "theirs").expect("a file");
    }
    cx.update(|cx| {
        set_read_only(root.clone(), ReadOnly::Files(held.to_vec()), cx);
        assert!(permit_text_copy(&root.join("notes"), cx).is_err());
        let html = &lattice_core::export::HTML;
        assert!(permit_export(&root.join("page"), html, cx).is_err());
        let (_, lands) = permit_text_copy(&root.join("spare"), cx).expect("a new file");
        assert_eq!(lands, root.join("spare.txt"));
    });
}

/// Renaming a compiled document clears the `.bib` its package wrote beside it,
/// and that removal is the person's too.
#[gpui::test]
fn a_cleared_build_bibliography_is_signed_by_who_renamed(cx: &mut TestAppContext) {
    let file = "mine-blx.bib".to_string();
    // Tracked only while no `mine.tex` stands beside it, which hides it.
    let project = project(std::slice::from_ref(&file), false, cx);
    fs::write(project.root.join("mine.tex"), "\\documentclass{article}\n").expect("a file");
    lattice_core::project::open(&project.root).expect("a project");
    lattice_core::project::set_compile_root(&project.root, "mine.tex").expect("compiled");
    let command = cx
        .update(|cx| permit(&project.root, |_| true, cx))
        .expect("nothing is drafted");
    disk::rename_entry(&command, &project.root, "mine.tex", "other.tex").expect("a rename");
    assert!(!project.root.join(&file).exists(), "the rename clears it");
    project.hear(&file, true, cx);
    let who = project
        .store
        .read_with(cx, |store, _| store.file_authors(&project.root, &file));
    assert_eq!(who, [Author::You]);
}

/// Once a deletion has been read, what the person makes there again is theirs,
/// whoever deleted it and whether or not the Agent's turn runs.
#[gpui::test]
fn a_file_the_person_makes_again_after_a_read_deletion_is_theirs(cx: &mut TestAppContext) {
    for (by_entry, turn) in [(true, false), (true, true), (false, false), (false, true)] {
        let project = one(cx);
        lattice_core::project::open(&project.root).expect("a project");
        if by_entry {
            let command = cx
                .update(|cx| permit(&project.root, |_| true, cx))
                .expect("nothing is drafted");
            disk::delete_entry(&command, &project.root, "main.tex").expect("a deletion");
        } else {
            fs::remove_file(project.root.join("main.tex")).expect("a deletion");
        }
        project.hear("main.tex", false, cx);
        assert_eq!(project.change("main.tex", cx), Some(Change::Deleted));
        project.write("main.tex", Who::Command, "NEW words\n", cx);
        project.hear("main.tex", turn, cx);
        assert_eq!(
            project.who("main.tex", "NEW", cx),
            [Author::You],
            "deleted through the entry {by_entry}, turn {turn}"
        );
    }
}
