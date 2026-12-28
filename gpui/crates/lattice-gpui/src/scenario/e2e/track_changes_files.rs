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
//! - a version restored from history becomes the original;
//! - with the setting on, a disk change waits while typing beside it or in
//!   it does not change the original under it.

use std::{fs, path::Path, time::Duration};

use anyhow::Result;
use gpui::{AsyncApp, Entity};
use serde_json::json;

use super::Steps;
use crate::{
    editor_panel::EditorPanel,
    history::review_mode::store::{self, Change},
    scenario::Run,
};

const WAIT: Duration = Duration::from_secs(8);
const NOTES: &str = "# Notes\n\nThe cat sat.\n\nThe end.\n";
const PLAN: &str = "# Plan\n\nFirst, read.\n\nThen, write.\n";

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
        self.with_window(cx, |_, window, cx| {
            editor.update(cx, |editor, cx| editor.review_reject_file(window, cx))
        })?;
        let back = self.on_disk(cx, &notes, Some(NOTES)).await;
        steps.check(
            "a Markdown file changed on disk is listed, and rejecting it puts its text back",
            on && listed && back,
            json!({ "on": on, "listed": listed, "back": back }),
        );

        // A new file, rejected from its own tab, then ⌘Z.
        fs::write(&fresh, "Made outside.\n")?;
        let listed = self.waits(cx, root, &[("fresh.md", Change::New)]).await;
        let made = self.open(cx, &fresh, Some(1))?;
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
            listed && gone && closed && returned && again,
            json!({
                "listed": listed, "gone": gone, "closed": closed,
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
            let written = [(
                "moved.md".to_string(),
                (Some(second.clone()), Some(theirs.clone())),
            )]
            .into_iter()
            .collect();
            let renamed = [("Plan.md".to_string(), "moved.md".to_string())];
            store::after_sync(root, &renamed, &written, cx);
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
        cx.update(|cx| crate::settings::update(cx, |settings| settings.mark_agent_changes = false));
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
