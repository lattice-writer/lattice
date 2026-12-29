//! Undoing a rejection of whole files (`history/review_mode/store/undo.rs`),
//! run by `track_changes_files.rs`:
//! - a rejected new file goes, with its tab, and ⌘Z brings it back, typed in
//!   another file, the pointer resting on the page beside it, or with no
//!   editor focused;
//! - one ⌘Z takes back a rejection of a new, an edited and a deleted file,
//!   whether it comes while they are being written or after.

use std::{cell::RefCell, collections::BTreeSet, fs, path::Path, rc::Rc};

use anyhow::Result;
use gpui::{App, AsyncApp, Entity, Pixels, Point};
use lattice_webview::Island;
use serde_json::json;

use super::{
    Steps,
    track_changes_files::{PLAN, WAIT},
};
use crate::{
    editor_panel::EditorPanel,
    history::review_mode::store::{self, Change},
    native,
    scenario::Run,
};

const FRESH: &str = "Made outside.\n";

impl Run {
    /// A new file, rejected from its own tab, then ⌘Z: in another file, and
    /// with the keyboard on the window alone, as when its tab was the last.
    pub(super) async fn undo_new_file(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
        fresh: &Path,
        notes: &Path,
    ) -> Result<()> {
        for (step, in_editor) in [
            (
                "a rejected new file goes and its tab closes, and ⌘Z brings it back",
                true,
            ),
            (
                "⌘Z with no editor focused brings a rejected new file back",
                false,
            ),
        ] {
            fs::write(fresh, FRESH)?;
            let listed = self.waits(cx, root, &[("fresh.md", Change::New)]).await;
            // Held to the end of the round: the app can let go of a closed
            // tab's editor any number of frames later.
            let made = self.open(cx, fresh, Some(1))?;
            let notices = cx.update(crate::notices::install);
            cx.update(|cx| notices.update(cx, |stack, cx| stack.clear(cx)));
            self.with_window(cx, |_, window, cx| {
                made.update(cx, |editor, cx| editor.review_reject_file(window, cx))
            })?;
            let gone = self.on_disk(cx, fresh, None).await;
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
            let ready = if in_editor {
                let notes = self.open(cx, notes, Some(1))?;
                self.point_at_page(cx, &notes).await?.is_some()
            } else {
                self.with_window(cx, |shell, window, cx| {
                    let window_alone = shell.read(cx).focus_handle.clone();
                    window.focus(&window_alone, cx);
                })?;
                true
            };
            let returned = {
                let _front = self.foreground(cx, "undo").await?;
                self.undo_key(cx).await?;
                self.on_disk(cx, fresh, Some(FRESH)).await
            };
            // Waiting again once the undo's write is recorded.
            let again = self.waits(cx, root, &[("fresh.md", Change::New)]).await;
            steps.check(
                step,
                listed && gone && closed && quiet && ready && returned && again,
                json!({
                    "listed": listed, "gone": gone, "closed": closed, "quiet": quiet,
                    "ready": ready, "returned": returned, "again": again,
                }),
            );
            drop(made);
            self.decide_files(cx, root, &["fresh.md"]).await;
        }
        Ok(())
    }

    /// A new file open in a tab, an edited one and a deleted one rejected at
    /// once from another file's list, then one ⌘Z there.
    pub(super) async fn undo_several_files(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
        editor: &Entity<EditorPanel>,
    ) -> Result<()> {
        const NAMES: [&str; 3] = ["extra.md", "fresh.md", "plan.md"];
        let [extra, fresh, plan] = NAMES.map(|name| root.join(name));
        let edited = PLAN.replace("read", "skim");
        let all = [
            ("extra.md", Change::Deleted),
            ("fresh.md", Change::New),
            ("plan.md", Change::Edited),
        ];
        for (step, at_once) in [
            (
                "⌘Z while rejected files are still being written takes every one back",
                true,
            ),
            (
                "⌘Z after a new, an edited and a deleted file were rejected takes every one back",
                false,
            ),
        ] {
            fs::write(&fresh, FRESH)?;
            fs::write(&plan, &edited)?;
            fs::remove_file(&extra)?;
            let listed = self.waits(cx, root, &all).await;
            self.open(cx, &fresh, Some(1))?;
            self.open(cx, &root.join("notes.md"), Some(1))?;
            // Polling could miss the moment between the rejection and its undo.
            let rejected = Rc::new(RefCell::new(BTreeSet::new()));
            let _watch = cx.update(|cx| {
                let (rejected, root) = (rejected.clone(), root.to_path_buf());
                let store = store::store(cx);
                cx.observe(&store, move |store, cx| {
                    let changes = store.read(cx).changes(&root);
                    rejected.borrow_mut().extend(
                        NAMES
                            .into_iter()
                            .filter(|name| changes.iter().all(|(path, _)| path != name)),
                    );
                })
            });
            self.with_window(cx, |_, window, cx| {
                let shown = NAMES.map(|name| {
                    (
                        name.to_string(),
                        store::store(cx).read(cx).version(root, name),
                    )
                });
                editor.update(cx, |editor, cx| {
                    editor.review_files(shown.to_vec(), false, window, cx)
                });
                if at_once {
                    // In the turn that rejected them, so no write has ended.
                    window.dispatch_action(Box::new(editor::actions::Undo), cx);
                }
            })?;
            let went = self
                .wait_for(cx, WAIT, |_, _| rejected.borrow().len() == NAMES.len())
                .await;
            if !at_once {
                let _front = self.foreground(cx, "undo").await?;
                self.undo_key(cx).await?;
            }
            let returned = self.waits(cx, root, &all).await
                && self.on_disk(cx, &fresh, Some(FRESH)).await
                && self.on_disk(cx, &plan, Some(&edited)).await
                && self.on_disk(cx, &extra, None).await;
            steps.check(
                step,
                listed && went && returned,
                json!({ "listed": listed, "went": went, "returned": returned }),
            );
            self.decide_files(cx, root, &NAMES).await;
        }
        Ok(())
    }

    /// Rests the pointer on the page drawn beside `editor`'s source, where an
    /// X server asks the page's window about a key before the source's.
    pub(super) async fn point_at_page(
        &self,
        cx: &mut AsyncApp,
        editor: &Entity<EditorPanel>,
    ) -> Result<Option<(Entity<Island>, Point<Pixels>)>> {
        let drawn = |cx: &App| {
            let document = editor.read(cx).markdown_document()?.read(cx);
            let island = document.island().filter(|_| document.is_drawn())?;
            let bounds = island.read(cx).bounds(cx)?;
            (!bounds.is_empty()).then(|| (island.clone(), bounds.center()))
        };
        self.wait_for(cx, WAIT, |_, cx| drawn(cx).is_some()).await;
        let page = cx.update(|cx| drawn(cx));
        if let Some((_, at)) = &page {
            native::send_mouse(self.native(cx)?, native::Mouse::Moved, *at)?;
        }
        Ok(page)
    }

    /// ⌘Z (Ctrl+Z off macOS) as the keyboard sends it. On macOS that is
    /// through the application: with no editor focused only the Edit menu
    /// takes the key, and GPUI drops a key sent straight to the window after
    /// the menu took the same one, as that press arriving a second time.
    pub(super) async fn undo_key(&self, cx: &mut AsyncApp) -> Result<()> {
        #[cfg(target_os = "macos")]
        {
            native::send_key_equivalent(self.native(cx)?, 'z')?;
            self.pump_frame(cx);
            Ok(())
        }
        #[cfg(not(target_os = "macos"))]
        self.press(cx, 'z', true).await
    }
}
