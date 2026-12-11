//! A press on the build chip or a status bar counter reaches the shell
//! wherever focus was left. Neither takes focus, and an action sent from the
//! window's focus reaches the window's root, above the shell's handlers, once
//! the focused element is no longer drawn (a reply field, dropped as its
//! reply was sent), so these presses go to the shell's own node
//! (`shell/dispatch.rs`).
//!
//! The focus is left as the writer leaves it: Reply… on a note in the
//! Annotations panel, the reply sent. The chip and the counter are then
//! clicked with the native pointer where the window draws them.

#![cfg(target_os = "macos")]

use std::{path::Path, time::Duration};

use anyhow::Result;
use gpui::{AsyncApp, Bounds, Focusable as _, Pixels};
use serde_json::json;

use super::Steps;
use crate::{
    annotations::{AnnotationRequest, model, store},
    native,
    scenario::Run,
};

/// The passage the note is made on, in the fixture's chapter.
const QUOTE: &str = "Introduction";

impl Run {
    async fn status_clicks(&self, cx: &mut AsyncApp, steps: &mut Steps, root: &Path) -> Result<()> {
        let editor = self.open(cx, &root.join("chapters/intro.tex"), Some(1))?;
        let loaded = self
            .wait_for(cx, Duration::from_secs(10), |_, cx| {
                store::try_store(cx).is_some_and(|store| store.read(cx).loaded(root))
            })
            .await;
        let text = self.editor_text(cx, &editor);
        let start = text.find(QUOTE).unwrap_or(0);
        let id = cx.update(|cx| {
            let author = store::author(root, cx);
            let note = model::new_note(
                "chapters/intro.tex",
                &text,
                start,
                start + QUOTE.len(),
                "Name the method here.",
                None,
                &author,
            )?;
            store::store(cx).update(cx, |store, cx| store.add(root, note, cx))
        });
        let Some(id) = id.filter(|_| loaded) else {
            steps.check(
                "with focus left on a sent reply's field, a click on the build chip builds",
                false,
                json!({ "loaded": loaded, "noted": false }),
            );
            return Ok(());
        };
        lattice_ui::parity::enable();
        let result = self.status_clicks_steps(cx, steps, &id).await;
        cx.update(|cx| {
            store::store(cx).update(cx, |store, cx| store.delete(root, &id, cx));
        });
        // Later modules start from the editor, as the writer's next click
        // would put them.
        self.with_window(cx, |_, window, cx| {
            let focus = editor.read(cx).focus_handle(cx);
            window.focus(&focus, cx);
        })?;
        result
    }

    async fn status_clicks_steps(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        id: &str,
    ) -> Result<()> {
        let _front = self.focused(cx, "status bar clicks").await?;

        // The build chip.
        let (replied, left) = self.leave_focus_on_sent_reply(cx, id).await?;
        let chip = self.drawn_region(cx, "build-chip").await;
        let before = self.builds(cx);
        if let Some(chip) = chip {
            self.native_click(cx, chip).await?;
        }
        let started = chip.is_some()
            && self
                .wait_for(cx, Duration::from_secs(10), |shell, cx| {
                    let shell = shell.read(cx);
                    shell.building() || shell.build_panel().read(cx).builds() > before
                })
                .await;
        let finished = started && self.built_after(cx, before).await;
        steps.check(
            "with focus left on a sent reply's field, a click on the build chip builds",
            replied && left && started && finished,
            json!({
                "replied": replied,
                "focus_left_the_shell": left,
                "chip_drawn": chip.is_some(),
                "build_started": started,
                "build_finished": finished,
            }),
        );

        // The Annotations counter, with the panel the reply was sent from
        // taken off screen first.
        let (replied, left) = self.leave_focus_on_sent_reply(cx, id).await?;
        self.with_window(cx, |shell, _, cx| {
            shell.update(cx, |shell, cx| shell.hide_view("comments", cx))
        })?;
        let hidden = self
            .wait_for(cx, Duration::from_secs(5), |shell, cx| {
                !shell.read(cx).view_on_screen("comments", cx)
            })
            .await;
        let still_left = !self.focus_in_shell(cx)?;
        let counter = self.drawn_region(cx, "status/annotations").await;
        if let Some(counter) = counter {
            self.native_click(cx, counter).await?;
        }
        let opened = counter.is_some()
            && self
                .wait_for(cx, Duration::from_secs(5), |shell, cx| {
                    shell.read(cx).view_on_screen("comments", cx)
                })
                .await;
        steps.check(
            "with focus left on a sent reply's field, a click on the Annotations counter opens the panel",
            replied && left && hidden && still_left && opened,
            json!({
                "replied": replied,
                "focus_left_the_shell": left && still_left,
                "panel_hidden": hidden,
                "counter_drawn": counter.is_some(),
                "panel_opened": opened,
            }),
        );
        Ok(())
    }

    /// Reply… on note `id`, which opens the Annotations panel with its reply
    /// field focused, then the reply sent, which drops the field; whether
    /// the reply was sent, and whether focus then left the shell's drawn
    /// tree, as it does in the app.
    async fn leave_focus_on_sent_reply(&self, cx: &mut AsyncApp, id: &str) -> Result<(bool, bool)> {
        self.with_window(cx, |shell, window, cx| {
            shell.update(cx, |shell, cx| {
                shell.on_annotation_request(&AnnotationRequest::Reply(id.to_string()), window, cx)
            })
        })?;
        let shell = self.shell.clone();
        let window = self.window;
        let in_shell = move |cx: &mut gpui::App| {
            window
                .update(cx, |_, window, cx| {
                    shell.read(cx).focus_handle(cx).contains_focused(window, cx)
                })
                .unwrap_or(false)
        };
        let typing = self
            .wait_for(cx, Duration::from_secs(5), {
                let in_shell = in_shell.clone();
                move |_, cx| in_shell(cx)
            })
            .await;
        let panel = self.with_window(cx, |shell, _, cx| shell.read(cx).annotations_panel())?;
        let replied = typing
            && self.with_window(cx, |_, window, cx| {
                panel.update(cx, |panel, cx| {
                    panel.scripted_reply("Done in the next draft.", window, cx)
                })
            })?;
        let left = replied
            && self
                .wait_for(cx, Duration::from_secs(5), move |_, cx| !in_shell(cx))
                .await;
        Ok((replied, left))
    }

    /// Whether the window's focus is in the shell's drawn tree, where an
    /// action sent from it reaches the shell's handlers.
    fn focus_in_shell(&self, cx: &mut AsyncApp) -> Result<bool> {
        self.with_window(cx, |shell, window, cx| {
            shell.read(cx).focus_handle(cx).contains_focused(window, cx)
        })
    }

    /// Where the window draws parity region `name`, drawn afresh.
    async fn drawn_region(&self, cx: &mut AsyncApp, name: &str) -> Option<Bounds<Pixels>> {
        lattice_ui::parity::forget(name);
        cx.update(|cx| cx.refresh_windows());
        let region = move || {
            lattice_ui::parity::regions()
                .get(name)
                .and_then(|region| region.bounds)
        };
        self.wait_for(cx, Duration::from_secs(3), {
            let region = region.clone();
            move |_, _| region().is_some()
        })
        .await;
        region()
    }

    /// A press of the native pointer at the middle of `bounds`, moved there
    /// first so the element under it is hovered, as a hand's would be.
    async fn native_click(&self, cx: &mut AsyncApp, bounds: Bounds<Pixels>) -> Result<()> {
        let at = bounds.center();
        let native = self.native(cx)?;
        native::send_mouse(native, native::Mouse::Moved, at)?;
        self.pause(cx, Duration::from_millis(150)).await;
        native::send_click(native, at)?;
        Ok(())
    }
}

/// This file's registration as the e2e module `status_clicks` (`registry.rs`).
pub(super) const MODULE: super::registry::Module = super::registry::Module {
    after: super::registry::After::Build,
    rank: 45,
    needs: &[],
    setup: false,
    covers: &[
        "gpui/crates/lattice-gpui/src/editor_status.rs",
        "gpui/crates/lattice-gpui/src/editor_status",
        "gpui/crates/lattice-gpui/src/shell/dispatch.rs",
    ],
    run: |run, cx, steps, fixture| Box::pin(run.status_clicks(cx, steps, &fixture.root)),
};
