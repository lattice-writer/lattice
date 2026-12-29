//! Which of a page and the source beside it takes the keys on Linux
//! (`gpui-webview-linux-keys.diff`), the pointer resting on the page all along:
//!
//! - after a press in the page, a letter lands at the page's caret;
//! - with the source focused again, a letter lands at the source's.

#![cfg(target_os = "linux")]

use std::{fs, path::Path, time::Duration};

use anyhow::{Context as _, Result};
use gpui::{AsyncApp, Focusable as _};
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

        let _front = self.foreground(cx, "keys in a page").await?;
        native::send_click(self.native(cx)?, at)?;
        let held = self
            .wait_for(cx, WAIT, |_, cx| {
                self.window
                    .update(cx, |_, window, cx| {
                        let page = island.read(cx).focus_handle(cx);
                        page.contains_focused(window, cx)
                    })
                    .unwrap_or(false)
            })
            .await;
        self.next_frame(cx).await;
        self.press(cx, 'q', false).await?;
        let in_page = self
            .wait_for(cx, WAIT, |_, cx| editor.read(cx).text(cx).contains('q'))
            .await;
        let after_page = self.editor_text(cx, &editor);

        self.open(cx, &path, Some(1))?;
        self.next_frame(cx).await;
        self.press(cx, 'w', false).await?;
        let in_source = self
            .wait_for(cx, WAIT, |_, cx| editor.read(cx).text(cx).starts_with('w'))
            .await;
        let after_source = self.editor_text(cx, &editor);
        steps.check(
            "a page beside the source takes the keys after a press in it, and the source once it is focused again",
            held && in_page && !after_page.starts_with('q') && in_source,
            json!({
                "page_focused": held, "after_page": after_page, "after_source": after_source,
            }),
        );
        self.close_panel(cx, &editor).await
    }
}
