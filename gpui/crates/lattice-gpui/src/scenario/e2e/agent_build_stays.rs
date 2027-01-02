#![cfg(target_os = "macos")]
//! An outside agent's compile that fails, asked over the MCP host while the
//! writer is in another `.tex`: their file, caret and keyboard stay, the
//! compile card and the agent's answer carry the error, and the writer's own
//! Build still goes to it.

use std::{path::Path, time::Duration};

use anyhow::Result;
use gpui::{AsyncApp, Entity, Focusable as _};
use serde_json::{Value, json};

use super::Steps;
use crate::{editor_panel::EditorPanel, scenario::Run, shell::mcp_host};

impl Run {
    /// The front editor's file, the caret's row in `editor`, and whether
    /// `editor` holds the keyboard.
    fn writer_place(&self, cx: &mut AsyncApp, editor: &Entity<EditorPanel>) -> Result<Value> {
        let row = self.cursor_row(cx, editor);
        self.with_window(cx, |shell, window, cx| {
            json!({
                "file": shell.read(cx).active_editor_path(cx),
                "row": row,
                "keyboard": editor.read(cx).editor().focus_handle(cx).is_focused(window),
            })
        })
    }

    async fn agent_build_stays(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
    ) -> Result<()> {
        let was_on = cx.update(|cx| crate::settings::get(cx).mcp_host);
        cx.update(|cx| mcp_host::set_enabled(true, cx));
        self.real_time(cx, Duration::from_millis(300), "bridge server starts")
            .await;
        let result = self.agent_build_stays_steps(cx, steps, root).await;
        cx.update(|cx| mcp_host::set_enabled(was_on, cx));
        result
    }

    async fn agent_build_stays_steps(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
    ) -> Result<()> {
        let notes = root.join("notes.tex");
        std::fs::write(&notes, "First note.\nSecond note.\nThird note.\n")?;
        // The write is a build input: let its build pass before the agent's.
        let before = self.builds(cx);
        self.built_after(cx, before).await;
        let editor = self.open(cx, &notes, Some(2))?;
        self.flushed(cx).await;
        let there = self.writer_place(cx, &editor)?;

        let agent = self.mcp_connect(cx, "e2e-agent").await?;
        let before = self.builds(cx);
        let (refused, answer) = self
            .mcp_tool(cx, &agent, "app_change", json!({ "build": "start" }))
            .await;
        self.flushed(cx).await;
        let stayed = self.writer_place(cx, &editor)?;
        let card = cx.update(|cx| {
            let panel = self.shell.read(cx).build_panel().read(cx);
            panel.card_shown() && panel.last().is_some_and(|last| !last.success)
        });
        steps.check(
            "an agent's failed compile leaves the writer's file, caret and keyboard where they are",
            there["file"] == "notes.tex"
                && there["row"] == 1
                && there["keyboard"] == true
                && stayed == there
                && self.builds(cx) > before,
            json!({ "before": there, "after": stayed }),
        );
        steps.check(
            "the agent's failed compile shows on the compile card and answers the agent with its error",
            !refused
                && card
                && answer["build"]["state"] == "failed"
                && answer["build"]["diagnostics"][0]["file"]
                    .as_str()
                    .is_some_and(|file| file.ends_with("intro.tex")),
            json!({ "card": card, "answer": answer }),
        );

        self.build(cx).await?;
        self.flushed(cx).await;
        let file = cx.update(|cx| self.shell.read(cx).active_editor_path(cx));
        steps.check(
            "the writer's own failed Build still goes to its first error",
            file.as_deref() == Some("chapters/intro.tex"),
            json!({ "file": file }),
        );
        Ok(())
    }
}

/// This file's registration as the e2e module `agent_build_stays`
/// (`registry.rs`).
pub(super) const MODULE: super::registry::Module = super::registry::Module {
    // The stage that has the broken build.
    after: super::registry::After::Vim,
    rank: 21,
    needs: &[],
    setup: false,
    covers: &[
        "gpui/crates/lattice-gpui/src/shell/agent_control.rs",
        "gpui/crates/lattice-gpui/src/shell/build.rs",
        "gpui/crates/lattice-gpui/src/shell/build/request.rs",
    ],
    run: |run, cx, steps, fixture| {
        Box::pin(async move { run.agent_build_stays(cx, steps, &fixture.root).await })
    },
};
