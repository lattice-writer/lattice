//! Which of a page and the source beside it takes the keys on Linux
//! (`gpui-webview-linux-keys.diff`), wherever the pointer is:
//!
//! - after a press in the page and the pointer moved off it, a letter lands at
//!   the page's caret, also once another window has had the keyboard;
//! - an app shortcut typed there reaches the app, which takes the keyboard back;
//! - with the source focused again, a letter lands at the source's though the
//!   pointer rests on the page.

#![cfg(target_os = "linux")]

use std::{fs, path::Path, time::Duration};

use anyhow::{Context as _, Result};
use gpui::{AsyncApp, Focusable as _, point, px};
use serde_json::json;

use super::Steps;
use crate::{native, scenario::Run};

const WAIT: Duration = Duration::from_secs(8);

pub(super) const MODULE: super::registry::Module = super::registry::Module {
    after: super::registry::After::Repair,
    rank: 61,
    needs: &[],
    setup: false,
    covers: &["gpui/crates/lattice-webview/", "gpui/patches/gpui-webview/"],
    run: |run, cx, steps, fixture| Box::pin(run.island_keys(cx, steps, &fixture.root)),
};

impl Run {
    async fn island_keys(&self, cx: &mut AsyncApp, steps: &mut Steps, root: &Path) -> Result<()> {
        let path = root.join("island-keys.md");
        fs::write(&path, "# Keys\n\nThe end.\n")?;
        let editor = self.open(cx, &path, Some(1))?;
        let (island, at) = self
            .point_at_page(cx, &editor)
            .await?
            .context("no page beside the source")?;

        // Above the page, on the title bar.
        let away = point(at.x, px(10.));

        let _front = self.foreground(cx, "keys in a page").await?;
        native::send_click(self.native(cx)?, at)?;
        let held = self
            .wait_for(cx, WAIT, |_, cx| {
                let focused = self
                    .window
                    .update(cx, |_, window, cx| {
                        let page = island.read(cx).focus_handle(cx);
                        page.contains_focused(window, cx)
                    })
                    .unwrap_or(false);
                focused && island.read(cx).holds_keyboard(cx)
            })
            .await;
        native::send_mouse(self.native(cx)?, native::Mouse::Moved, away)?;
        self.next_frame(cx).await;
        self.press(cx, 'q', false).await?;
        let in_page = self
            .wait_for(cx, WAIT, |_, cx| editor.read(cx).text(cx).contains('q'))
            .await;
        let after_page = self.editor_text(cx, &editor);
        steps.check(
            "a page beside the source takes the keys after a press in it, the pointer moved off it",
            held && in_page && !after_page.starts_with('q'),
            json!({ "page_focused": held, "after_page": after_page }),
        );

        native::drop_keyboard()?;
        let dropped = self
            .wait_for(cx, WAIT, |_, cx| !island.read(cx).holds_keyboard(cx))
            .await;
        self.next_frame(cx).await;
        native::bring_to_front(self.native(cx)?);
        let returned = self
            .wait_for(cx, WAIT, |_, cx| island.read(cx).holds_keyboard(cx))
            .await;
        self.press(cx, 'r', false).await?;
        let in_page_again = self
            .wait_for(cx, WAIT, |_, cx| editor.read(cx).text(cx).contains("qr"))
            .await;
        steps.check(
            "the page takes the keys again once the app has the keyboard back from another window",
            dropped && returned && in_page_again,
            json!({ "dropped": dropped, "returned": returned, "text": self.editor_text(cx, &editor) }),
        );

        // The count tells the page's forwarding from a key that went to GPUI by itself.
        let (relay, forwards) = cx.update(|cx| {
            let stats = island.read(cx).stats();
            (stats.relay.clone(), stats.shortcuts)
        });
        self.press(cx, 'P', true).await?;
        let opened = self
            .wait_for(cx, WAIT, |shell, cx| {
                shell.read(cx).palette_rows(cx).is_some()
            })
            .await;
        let left = self
            .wait_for(cx, WAIT, |_, cx| !island.read(cx).holds_keyboard(cx))
            .await;
        let forwarded = cx.update(|cx| island.read(cx).stats().shortcuts) - forwards;
        steps.check(
            "Ctrl+Shift+P typed in the page, the pointer off it, opens the app's palette, which takes the keyboard",
            opened && left && forwarded == 1,
            json!({ "opened": opened, "left": left, "forwarded": forwarded, "relay": relay }),
        );
        self.with_window(cx, |shell, window, cx| {
            shell.update(cx, |shell, cx| shell.close_overlays(window, cx))
        })?;
        self.next_frame(cx).await;
        native::send_mouse(self.native(cx)?, native::Mouse::Moved, at)?;

        self.open(cx, &path, Some(1))?;
        self.next_frame(cx).await;
        self.press(cx, 'w', false).await?;
        let in_source = self
            .wait_for(cx, WAIT, |_, cx| editor.read(cx).text(cx).starts_with('w'))
            .await;
        let after_source = self.editor_text(cx, &editor);
        steps.check(
            "the source takes the keys once focused again, the pointer resting on the page",
            in_source,
            json!({ "after_source": after_source }),
        );
        self.close_panel(cx, &editor).await
    }
}
