//! The e2e checks of tracked changes beyond the open `.tex` file
//! (`history/review_mode/store/`): any text file, new, deleted and renamed
//! ones, and the setting that marks the Agent's changes. Changes arrive as
//! another program's writes, and what is asserted is what is on disk.
//!
//! - a Markdown file changed on disk is listed and rejected back;
//! - a rejected new file goes, with its tab, and ⌘Z brings it back;
//! - a rejected deletion returns;
//! - a file written after its change was listed is left alone;
//! - a rename by letter case keeps the original, and so does a co-author's
//!   rename with edits, carried by a sync;
//! - a rename a sync does not name, the same text gone and arrived, keeps the
//!   original and what waits;
//! - a version restored from history becomes the original;
//! - a Git merge moves the original once, by what it changed, whether the
//!   watcher or the sync hears of it first; a branch switch replaces it;
//! - with the setting on, a disk change waits while typing beside it or in
//!   it does not change the original under it; a sentence typed or pasted
//!   over a change, in the source or the Visual editor, stays with that change;
//!   ⌘Z after taking the Agent's word out puts its change back to wait.

use std::{fs, path::Path, time::Duration};

use anyhow::{Result, ensure};
use gpui::{AsyncApp, Entity};
use lattice_core::overleaf::OverleafSyncResult;
use serde_json::json;

use super::Steps;
use crate::{
    editor_panel::{DocumentView, EditorPanel},
    history::review_mode::store::{self, Change},
    scenario::Run,
    structured::{MarkdownEvent, StructuredEvent},
};

const WAIT: Duration = Duration::from_secs(8);
const NOTES: &str = "# Notes\n\nThe cat sat.\n\nThe end.\n";
const PLAN: &str = "# Plan\n\nFirst, read.\n\nThen, write.\n";

/// How the writer puts words over a change.
#[derive(Clone, Copy, PartialEq)]
enum Typing {
    /// A key at a time in the source.
    Source,
    /// A key at a time in the Visual editor, whose edits carry no caret.
    VisualPage,
    /// All at once in the source. Its full stops are those around it, which
    /// only the buffer's own edit tells apart.
    Pasted,
}

impl Typing {
    /// The step's name, and the words.
    fn step(self) -> (&'static str, &'static str) {
        match self {
            Typing::Source => (
                "a sentence typed over a change, its full stops and all, stays with the change",
                "He left. Then sang",
            ),
            Typing::VisualPage => (
                "a sentence typed over a change in the Visual editor stays with the change",
                "He left. Then sang",
            ),
            Typing::Pasted => (
                "a sentence pasted over a change stays with the change",
                "He left. A bird sang",
            ),
        }
    }
}

impl Run {
    pub(super) async fn track_changes_files(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
    ) -> Result<()> {
        let [notes, plan, spelled, moved, fresh] =
            ["notes.md", "plan.md", "Plan.md", "moved.md", "fresh.md"].map(|name| root.join(name));
        fs::write(&notes, NOTES)?;
        fs::write(&plan, PLAN)?;
        let editor = self.open(cx, &notes, Some(1))?;
        self.with_window(cx, |shell, _, cx| {
            shell.update(cx, |shell, cx| shell.toggle_review_mode(cx))
        })?;
        let on = self.tracked_base(cx, root, "plan.md", PLAN).await;

        // Another program's edit of an open Markdown file.
        fs::write(&notes, NOTES.replace("cat", "dog"))?;
        let listed = self.waits(cx, root, &[("notes.md", Change::Edited)]).await;
        // The editor reads the file apart from tracking, and a rejection of
        // text it does not show yet is refused.
        let shown = self
            .wait_for(cx, WAIT, |_, cx| editor.read(cx).text(cx).contains("dog"))
            .await;
        self.with_window(cx, |_, window, cx| {
            editor.update(cx, |editor, cx| editor.review_reject_file(window, cx))
        })?;
        let back = self.on_disk(cx, &notes, Some(NOTES)).await;
        steps.check(
            "a Markdown file changed on disk is listed, and rejecting it puts its text back",
            on && listed && shown && back,
            json!({ "on": on, "listed": listed, "shown": shown, "back": back }),
        );

        // A new file, rejected from its own tab, then ⌘Z.
        fs::write(&fresh, "Made outside.\n")?;
        let listed = self.waits(cx, root, &[("fresh.md", Change::New)]).await;
        let made = self.open(cx, &fresh, Some(1))?;
        let notices = cx.update(crate::notices::install);
        cx.update(|cx| notices.update(cx, |stack, cx| stack.clear(cx)));
        self.with_window(cx, |_, window, cx| {
            made.update(cx, |editor, cx| editor.review_reject_file(window, cx))
        })?;
        drop(made);
        let gone = self.on_disk(cx, &fresh, None).await;
        let closed = self
            .wait_for(cx, WAIT, |shell, cx| {
                shell
                    .read(cx)
                    .active_editor()
                    .is_none_or(|editor| editor.read(cx).relative() != "fresh.md")
            })
            .await;
        // The writer's own rejection is no outside deletion to report.
        let quiet = cx.update(|cx| {
            let titles = notices.read(cx).titles();
            !titles.iter().any(|title| title.contains("fresh.md"))
        });
        let editor = self.open(cx, &notes, Some(1))?;
        {
            let _front = self.focused(cx, "editor").await?;
            self.press(cx, 'z', true).await?;
        }
        let returned = self.on_disk(cx, &fresh, Some("Made outside.\n")).await;
        // Waiting again once the undo's write is recorded.
        let again = self.waits(cx, root, &[("fresh.md", Change::New)]).await;
        steps.check(
            "a rejected new file goes and its tab closes, and ⌘Z brings it back",
            listed && gone && closed && quiet && returned && again,
            json!({
                "listed": listed, "gone": gone, "closed": closed, "quiet": quiet,
                "returned": returned, "again": again,
            }),
        );
        self.decide_files(cx, root, &["fresh.md"]).await;

        // A deletion.
        fs::remove_file(&plan)?;
        let listed = self.waits(cx, root, &[("plan.md", Change::Deleted)]).await;
        self.decide_files(cx, root, &["plan.md"]).await;
        let back = self.on_disk(cx, &plan, Some(PLAN)).await;
        steps.check(
            "a rejected deletion returns with its text",
            listed && back,
            json!({ "listed": listed, "back": back }),
        );

        // Written again between the list and the rejection.
        let first = PLAN.replace("read", "look");
        let second = PLAN.replace("read", "listen");
        fs::write(&plan, &first)?;
        let listed = self.waits(cx, root, &[("plan.md", Change::Edited)]).await;
        let write = self.with_window(cx, |_, _, cx| {
            store::store(cx).update(cx, |store, cx| {
                let decisions = store.rejections(root, &["plan.md".to_string()]);
                // Before the watcher can tell of it.
                fs::write(&plan, &second).ok();
                store.write(root, decisions, cx)
            })
        })?;
        let written = write.await.len();
        let kept = fs::read_to_string(&plan).ok().as_deref() == Some(second.as_str());
        steps.check(
            "a file written after its change was listed is left alone",
            listed && written == 0 && kept,
            json!({ "listed": listed, "written": written, "kept": kept }),
        );

        // Renamed by case alone with the change still waiting.
        let read = self
            .wait_for(cx, WAIT, |_, cx| {
                store::store(cx).read(cx).holds(root, "plan.md").as_deref() == Some(second.as_str())
            })
            .await;
        fs::rename(&plan, &spelled)?;
        let followed = self.waits(cx, root, &[("Plan.md", Change::Edited)]).await
            && self.tracked_base(cx, root, "Plan.md", PLAN).await;
        steps.check(
            "a rename by letter case alone keeps the file's original",
            read && followed,
            json!({ "read": read, "followed": followed }),
        );

        // A co-author's rename with an edit, carried by a sync.
        let theirs = second.replace("write", "draw");
        let original = PLAN.replace("write", "draw");
        self.with_window(cx, |_, _, cx| {
            fs::rename(&spelled, &moved).ok();
            fs::write(&moved, &theirs).ok();
            let result = OverleafSyncResult {
                written: [(
                    "moved.md".to_string(),
                    (Some(second.clone()), Some(theirs.clone())),
                )]
                .into_iter()
                .collect(),
                renamed: vec![("Plan.md".to_string(), "moved.md".to_string())],
                ..Default::default()
            };
            store::after_sync(root, &result, cx);
        })?;
        let carried = self.waits(cx, root, &[("moved.md", Change::Edited)]).await
            && self.tracked_base(cx, root, "moved.md", &original).await;
        self.decide_files(cx, root, &["moved.md"]).await;
        let back = self.on_disk(cx, &moved, Some(&original)).await;
        steps.check(
            "a co-author's rename carried by a sync keeps the original, moved by their edit",
            carried && back,
            json!({ "carried": carried, "back": back }),
        );

        // An edit already synced up still waits when a co-author renames the
        // file: the sync names no rename, only one file gone and one arrived.
        fs::write(&moved, original.replace("draw", "sketch"))?;
        let waiting = self.waits(cx, root, &[("moved.md", Change::Edited)]).await;
        let renamed = root.join("renamed.md");
        let text = fs::read_to_string(&moved)?;
        self.with_window(cx, |_, _, cx| {
            fs::rename(&moved, &renamed).ok();
            let result = OverleafSyncResult {
                written: [
                    ("moved.md".to_string(), (Some(text.clone()), None)),
                    ("renamed.md".to_string(), (None, Some(text.clone()))),
                ]
                .into_iter()
                .collect(),
                ..Default::default()
            };
            store::after_sync(root, &result, cx);
        })?;
        let kept = self
            .waits(cx, root, &[("renamed.md", Change::Edited)])
            .await
            && self.tracked_base(cx, root, "renamed.md", &original).await;
        fs::rename(&renamed, &moved)?;
        let returned = self.waits(cx, root, &[("moved.md", Change::Edited)]).await;
        self.decide_files(cx, root, &["moved.md"]).await;
        let back = self.on_disk(cx, &moved, Some(&original)).await;
        steps.check(
            "a rename the sync does not name keeps the original and what waits",
            waiting && kept && returned && back,
            json!({ "waiting": waiting, "kept": kept, "returned": returned, "back": back }),
        );

        // History brings back an older version while a change waits.
        fs::write(&moved, "Elsewhere.\n")?;
        let waiting = self.waits(cx, root, &[("moved.md", Change::Edited)]).await;
        let older = "# Plan\n\nAn older draft.\n";
        self.with_window(cx, |_, _, cx| {
            fs::write(&moved, older).ok();
            let files = vec![("moved.md".to_string(), Some(older.to_string()))];
            store::store(cx).update(cx, |store, cx| store.restored(root, files, cx))
        })?;
        let settled =
            self.waits(cx, root, &[]).await && self.tracked_base(cx, root, "moved.md", older).await;
        steps.check(
            "a version restored over a waiting change is the new original, with nothing left to review",
            waiting && settled,
            json!({ "waiting": waiting, "settled": settled }),
        );

        self.merges_and_switches(cx, steps, root, &moved).await?;

        self.with_window(cx, |_, _, cx| {
            let root = root.to_path_buf();
            store::store(cx).update(cx, |store, cx| store.stop(&root, cx))
        })?;
        self.track_agent_setting(cx, steps, root, &editor, &notes)
            .await?;

        self.with_window(cx, |_, _, cx| {
            let root = root.to_path_buf();
            store::store(cx).update(cx, |store, cx| store.stop(&root, cx))
        })?;
        for path in [&notes, &moved] {
            fs::remove_file(path)?;
        }
        Ok(())
    }

    /// What Git brings into `path` while a change waits there.
    async fn merges_and_switches(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
        path: &Path,
    ) -> Result<()> {
        // Far enough apart for Git to merge edits of each.
        const START: &str = "# Plan\n\nAlpha.\n\none\n\nBeta.\n\ntwo\n\nGamma.\n";
        let own_repository = !root.join(".git").exists();
        fs::write(path, START)?;
        self.with_window(cx, |_, _, cx| {
            let files = vec![("moved.md".to_string(), Some(START.to_string()))];
            store::store(cx).update(cx, |store, cx| store.restored(root, files, cx))
        })?;
        git(root, &["init", "--quiet"])?;
        git(root, &["add", "moved.md"])?;
        git(root, &["commit", "--quiet", "-m", "start"])?;
        for (branch, from, to) in [
            ("first", "Gamma.", "Gamma, theirs."),
            ("second", "Beta.", "Beta, theirs."),
            ("other", "Alpha.", "Another branch."),
        ] {
            git(root, &["checkout", "--quiet", "-b", branch])?;
            fs::write(path, START.replace(from, to))?;
            git(root, &["commit", "--quiet", "-am", branch])?;
            git(root, &["checkout", "--quiet", "-"])?;
        }

        // Heard of with nothing changed, after the repository was made.
        fs::write(path, START)?;
        self.real_time(
            cx,
            Duration::from_secs(1),
            "the watcher sees the repository",
        )
        .await;
        git(root, &["merge", "--quiet", "--no-edit", "first"])?;
        let first = "# Plan\n\nAlpha.\n\none\n\nBeta.\n\ntwo\n\nGamma, theirs.\n";
        let alone =
            self.tracked_base(cx, root, "moved.md", first).await && self.waits(cx, root, &[]).await;
        steps.check(
            "a Git merge in a repository made since tracking started leaves nothing to review",
            alone,
            json!({ "alone": alone }),
        );

        let mine = |text: &str| text.replace("Alpha.", "Alpha, by the agent.");
        fs::write(path, mine(first))?;
        let waiting = self.waits(cx, root, &[("moved.md", Change::Edited)]).await;
        git(root, &["commit", "--quiet", "-am", "by the agent"])?;
        git(root, &["merge", "--quiet", "--no-edit", "second"])?;
        // As a sync through Git ends: it names no file it wrote.
        self.with_window(cx, |_, _, cx| {
            let result = OverleafSyncResult {
                pulled: vec!["moved.md".to_string()],
                ..Default::default()
            };
            store::after_sync(root, &result, cx);
        })?;
        let both = "# Plan\n\nAlpha.\n\none\n\nBeta, theirs.\n\ntwo\n\nGamma, theirs.\n";
        let merged = self.tracked_base(cx, root, "moved.md", both).await;
        // Time for the watcher to hear of it too, and not to move it again.
        self.real_time(cx, Duration::from_secs(1), "nothing may move it again")
            .await;
        let once = self.tracked_base(cx, root, "moved.md", both).await
            && self.waits(cx, root, &[("moved.md", Change::Edited)]).await;
        steps.check(
            "a Git merge moves the original once, and a committed change still waits",
            waiting && merged && once,
            json!({ "waiting": waiting, "merged": merged, "once": once }),
        );

        git(root, &["checkout", "--quiet", "other"])?;
        let other = "# Plan\n\nAnother branch.\n\none\n\nBeta.\n\ntwo\n\nGamma.\n";
        let switched =
            self.tracked_base(cx, root, "moved.md", other).await && self.waits(cx, root, &[]).await;
        steps.check(
            "a branch switch makes its version the original",
            switched,
            json!({ "switched": switched }),
        );
        if own_repository {
            fs::remove_dir_all(root.join(".git")).ok();
        }
        Ok(())
    }

    /// With the setting on, what arrives on disk waits and what is typed does
    /// not, beside it or in it.
    async fn track_agent_setting(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
        editor: &Entity<EditorPanel>,
        notes: &Path,
    ) -> Result<()> {
        cx.update(|cx| crate::settings::update(cx, |settings| settings.mark_agent_changes = true));
        let on = self.tracked_base(cx, root, "notes.md", NOTES).await;
        fs::write(notes, NOTES.replace("cat", "dog"))?;
        let waits = self.waits(cx, root, &[("notes.md", Change::Edited)]).await;
        let shown = self
            .wait_for(cx, WAIT, |_, cx| editor.read(cx).text(cx).contains("dog"))
            .await;
        let type_at = |cx: &mut AsyncApp, after: &str, typed: &str| {
            let at = self
                .editor_text(cx, editor)
                .find(after)
                .map(|at| at + after.len());
            self.with_window(cx, |_, window, cx| {
                editor.update(cx, |editor, cx| {
                    if let Some(at) = at {
                        editor.replace_range(at, at, typed, at + typed.len(), window, cx);
                    }
                })
            })
        };
        type_at(cx, "The end.", " Mine.")?;
        let beside = NOTES.replace("The end.", "The end. Mine.");
        let advanced = self.tracked_base(cx, root, "notes.md", &beside).await;
        type_at(cx, "dog", "s")?;
        let inside = self
            .wait_for(cx, WAIT, |_, cx| {
                editor.read(cx).text(cx).contains("dogs")
                    && store::store(cx)
                        .read(cx)
                        .base_for(root, "notes.md")
                        .as_deref()
                        == Some(beside.as_str())
            })
            .await;
        let save = self.with_window(cx, |_, _, cx| {
            editor.update(cx, |editor, cx| editor.save(cx))
        })?;
        save.await?;
        self.with_window(cx, |_, window, cx| {
            editor.update(cx, |editor, cx| editor.review_reject_file(window, cx))
        })?;
        let back = self.on_disk(cx, notes, Some(&beside)).await;
        steps.check(
            "with the setting on, a disk change waits while typing does not, and rejecting it after typing inside it restores the original",
            on && waits && shown && advanced && inside && back,
            json!({
                "on": on, "waits": waits, "shown": shown,
                "advanced": advanced, "inside": inside, "back": back,
            }),
        );

        for way in [Typing::Source, Typing::VisualPage, Typing::Pasted] {
            fs::write(notes, beside.replace("The cat sat", "A dog ran"))?;
            let waits = self.waits(cx, root, &[("notes.md", Change::Edited)]).await;
            let shown = self
                .wait_for(cx, WAIT, |_, cx| {
                    editor.read(cx).text(cx).contains("A dog ran")
                })
                .await;
            let (step, words) = way.step();
            self.type_over(cx, editor, "A dog ran", words, way)?;
            let typed = self.editor_text(cx, editor).contains(words);
            let kept = self.tracked_base(cx, root, "notes.md", &beside).await;
            let save = self.with_window(cx, |_, _, cx| {
                editor.update(cx, |editor, cx| editor.save(cx))
            })?;
            save.await?;
            self.with_window(cx, |_, window, cx| {
                editor.update(cx, |editor, cx| {
                    editor.set_document_view(DocumentView::Source, window, cx);
                    editor.review_reject_file(window, cx)
                })
            })?;
            let back = self.on_disk(cx, notes, Some(&beside)).await;
            steps.check(
                step,
                waits && shown && typed && kept && back,
                json!({
                    "waits": waits, "shown": shown, "typed": typed,
                    "kept": kept, "back": back,
                }),
            );
        }

        let added = beside.replace("The cat", "The big cat");
        fs::write(notes, &added)?;
        let waits = self.waits(cx, root, &[("notes.md", Change::Edited)]).await;
        let shown = self
            .wait_for(cx, WAIT, |_, cx| editor.read(cx).text(cx) == added)
            .await;
        self.real_time(
            cx,
            Duration::from_secs(1),
            "⌘Z would take the reload back with a deletion made right after it",
        )
        .await;
        if let Some(at) = added.find("big ") {
            self.with_window(cx, |_, window, cx| {
                editor.update(cx, |editor, cx| {
                    editor.replace_range(at, at + "big ".len(), "", at, window, cx);
                })
            })?;
        }
        let taken = self.waits(cx, root, &[]).await;
        {
            let _front = self.focused(cx, "editor").await?;
            self.press(cx, 'z', true).await?;
        }
        let again = self.waits(cx, root, &[("notes.md", Change::Edited)]).await;
        let original = self.tracked_base(cx, root, "notes.md", &beside).await;
        let save = self.with_window(cx, |_, _, cx| {
            editor.update(cx, |editor, cx| editor.save(cx))
        })?;
        save.await?;
        self.with_window(cx, |_, window, cx| {
            editor.update(cx, |editor, cx| editor.review_reject_file(window, cx))
        })?;
        let back = self.on_disk(cx, notes, Some(&beside)).await;
        steps.check(
            "with the setting on, ⌘Z after taking the Agent's word out puts its change back to wait",
            waits && shown && taken && again && original && back,
            json!({
                "waits": waits, "shown": shown, "taken": taken,
                "again": again, "original": original, "back": back,
            }),
        );
        cx.update(|cx| crate::settings::update(cx, |settings| settings.mark_agent_changes = false));
        Ok(())
    }

    /// `words` over `over` in the open file, by `way`.
    fn type_over(
        &self,
        cx: &mut AsyncApp,
        editor: &Entity<EditorPanel>,
        over: &str,
        words: &str,
        way: Typing,
    ) -> Result<()> {
        let Some(start) = self.editor_text(cx, editor).find(over) else {
            return Ok(());
        };
        if way == Typing::VisualPage {
            self.with_window(cx, |_, window, cx| {
                editor.update(cx, |editor, cx| {
                    editor.set_document_view(DocumentView::Preview, window, cx)
                })
            })?;
        }
        let keys: Vec<String> = match way {
            Typing::Pasted => vec![words.to_string()],
            _ => words.chars().map(String::from).collect(),
        };
        let (mut from, mut to) = (start, start + over.len());
        for key in keys {
            let caret = from + key.len();
            if way == Typing::VisualPage {
                // The page's own message: the whole text, and no caret moved.
                let base = self.editor_text(cx, editor);
                let mut source = base.clone();
                source.replace_range(from..to, &key);
                self.with_window(cx, |_, _, cx| {
                    let Some(document) = editor.read(cx).markdown_document().cloned() else {
                        return;
                    };
                    document.update(cx, |_, cx| {
                        cx.emit(StructuredEvent::Markdown(MarkdownEvent::Edit {
                            base,
                            source,
                            join: None,
                        }))
                    });
                })?;
            } else {
                self.with_window(cx, |_, window, cx| {
                    editor.update(cx, |editor, cx| {
                        editor.replace_range(from, to, &key, caret, window, cx);
                    })
                })?;
            }
            (from, to) = (caret, caret);
        }
        Ok(())
    }

    /// Reject what waits in `paths` and wait for the writes.
    async fn decide_files(&self, cx: &mut AsyncApp, root: &Path, paths: &[&str]) {
        let paths: Vec<String> = paths.iter().map(ToString::to_string).collect();
        let write = self.with_window(cx, |_, _, cx| {
            store::store(cx).update(cx, |store, cx| {
                let decisions = store.rejections(root, &paths);
                store.write(root, decisions, cx)
            })
        });
        if let Ok(write) = write {
            write.await;
        }
    }

    /// Wait until exactly `expected` waits for review.
    async fn waits(&self, cx: &mut AsyncApp, root: &Path, expected: &[(&str, Change)]) -> bool {
        self.wait_for(cx, WAIT, |_, cx| {
            let changes = store::store(cx).read(cx).changes(root);
            changes.len() == expected.len()
                && expected.iter().all(|(path, change)| {
                    changes
                        .iter()
                        .any(|(found, waiting)| found == path && waiting == change)
                })
        })
        .await
    }

    async fn tracked_base(&self, cx: &mut AsyncApp, root: &Path, path: &str, base: &str) -> bool {
        self.wait_for(cx, WAIT, |_, cx| {
            store::store(cx).read(cx).base_for(root, path).as_deref() == Some(base)
        })
        .await
    }

    async fn on_disk(&self, cx: &mut AsyncApp, path: &Path, text: Option<&str>) -> bool {
        self.wait_for(cx, WAIT, |_, _| {
            fs::read_to_string(path).ok().as_deref() == text
        })
        .await
    }
}

fn git(root: &Path, args: &[&str]) -> Result<()> {
    let status = std::process::Command::new("git")
        .current_dir(root)
        .args([
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
        ])
        .args(["-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"])
        .args(args)
        .status()?;
    ensure!(status.success(), "git {args:?} failed");
    Ok(())
}

/// This file's registration as the e2e module `track_changes_files`
/// (`registry.rs`).
pub(super) const MODULE: super::registry::Module = super::registry::Module {
    after: super::registry::After::Build,
    rank: 44,
    needs: &[],
    setup: false,
    covers: &[
        "gpui/crates/lattice-gpui/src/history/review_mode",
        "gpui/crates/lattice-gpui/src/editor_panel/review_marks/decide.rs",
    ],
    run: |run, cx, steps, fixture| Box::pin(run.track_changes_files(cx, steps, &fixture.root)),
};
