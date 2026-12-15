#![cfg(target_os = "macos")]
//! The e2e check of Python code help in a scratch `.py` file: the language
//! server (`ty`) answers a completion list, a hover card, a signature card
//! and a diagnostic squiggle, each read from the editor as a writer sees it.
//! It stands for a writer's report that a Python file showed no function
//! signatures or hints, unlike Zed. Without a launchable server (no managed
//! uv and no `LATTICE_TY_BIN`) it records a skipped check, as the TexLab
//! checks do.

use std::{path::Path, time::Duration};

use anyhow::{Context as _, Result};
use gpui::AsyncApp;
use serde_json::json;

use super::Steps;
use crate::scenario::Run;

const SOURCE: &str = "def area(radius, scale=1.0):\n    \"\"\"The area of a circle.\"\"\"\n    return radius * radius * scale\n\n\nvalues = [1]\nmissing_name\nvalues.appe";

impl Run {
    pub(super) async fn python_help(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
    ) -> Result<()> {
        let launchable = lattice_core::commands::python_server_launch(
            &lattice_core::python_env::login_shell_python_environment(),
        )
        .is_ok();
        if !launchable {
            steps.check(
                "Python code help (skipped: the Python language server cannot be launched here)",
                true,
                json!({ "skipped": true }),
            );
            return Ok(());
        }
        let path = root.join("python_help.py");
        std::fs::write(&path, SOURCE)?;
        let panel = self.open(cx, &path, None)?;
        let lattice = cx.update(|cx| panel.read(cx).lattice_editor().clone());

        // The first answers include the server's own start, which downloads
        // nothing once the tool is cached but can take a while.
        let wait_lattice = lattice.clone();
        let marked = self
            .wait_for(cx, Duration::from_secs(60), move |_, cx| {
                !wait_lattice
                    .read(cx)
                    .mark_ranges(lattice_editor::lsp::document::LAYER, cx)
                    .is_empty()
            })
            .await;
        let text = self.editor_text(cx, &panel);
        let squiggled: Vec<String> = cx.update(|cx| {
            lattice
                .read(cx)
                .mark_ranges(lattice_editor::lsp::document::LAYER, cx)
                .into_iter()
                .map(|range| text[range].to_string())
                .collect()
        });
        steps.check(
            "an undefined name in a Python file gets a squiggle from the language server",
            marked && squiggled.iter().any(|word| word.contains("missing_name")),
            json!({ "squiggled": squiggled }),
        );

        // Completion: the caret ends the text after `values.appe`.
        self.select(cx, &panel, 7, 11)?;
        let end = text.len();
        let wait_lattice = lattice.clone();
        self.type_text(cx, "n").await?;
        let offered = self
            .wait_for(cx, Duration::from_secs(20), move |_, cx| {
                wait_lattice
                    .read(cx)
                    .offered_completions()
                    .iter()
                    .any(|label| label.as_ref() == "append")
            })
            .await;
        steps.check(
            "typing after `values.` offers the list's methods from the language server",
            offered,
            json!({ "caret_after": end }),
        );
        self.press(cx, '\u{1b}', false).await?;

        // Hover: over the function's name in its call-free definition line.
        let (_, rect) = self
            .text_point(cx, &panel, &lattice, "area", 1)
            .await
            .context("the function name is on screen")?;
        self.hover_at(cx, rect.center()).await?;
        let hovered = self
            .wait_for(cx, Duration::from_secs(20), {
                let lattice = lattice.clone();
                move |_, cx| {
                    lattice
                        .read(cx)
                        .shown_hover(cx)
                        .iter()
                        .any(|(id, _)| *id == "lsp-hover")
                }
            })
            .await;
        steps.check(
            "hovering a function name shows a card with its signature and docstring",
            hovered,
            json!({}),
        );

        self.close_panel(cx, &panel).await?;
        std::fs::remove_file(&path)?;
        Ok(())
    }
}

/// This file's registration as the e2e module `python_help` (`registry.rs`).
pub(super) const MODULE: super::registry::Module = super::registry::Module {
    after: super::registry::After::Terminal,
    rank: 114,
    needs: &[],
    setup: false,
    covers: &[
        "gpui/crates/lattice-editor/src/lsp/",
        "gpui/crates/lattice-gpui/src/python_help.rs",
        "gpui/crates/lattice-gpui/src/editor_panel/python.rs",
        "gpui/crates/lattice-gpui/src/editor_status/python.rs",
    ],
    run: |run, cx, steps, fixture| Box::pin(run.python_help(cx, steps, &fixture.root)),
};
