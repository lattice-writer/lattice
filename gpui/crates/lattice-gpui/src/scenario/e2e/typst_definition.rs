#![cfg(target_os = "macos")]
//! The e2e checks of go to definition in a Typst source
//! (`editor_panel/definition.rs`, `lattice-editor/src/typst.rs`): F12 with the
//! caret in the path an `#include` writes opens that file, and a native
//! ⌘-click on the path does too. The journal and the entry it includes are
//! written into the scratch project for this module and taken out after, as
//! `latex_visual_figures` writes its chapter.

use std::{path::Path, time::Duration};

use anyhow::{Context as _, Result};
use gpui::{AsyncApp, Keystroke, point, px};
use serde_json::json;

use super::Steps;
use crate::{native, scenario::Run};

const JOURNAL: &str = "e2e-journal.typ";
const ENTRY: &str = "entries/e2e-one.typ";
const JOURNAL_TEXT: &str = "#include \"entries/e2e-one.typ\"\n";
const ENTRY_TEXT: &str = "= One\n\nThe entry the journal includes.\n";

impl Run {
    async fn typst_definition(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
    ) -> Result<()> {
        std::fs::create_dir_all(root.join("entries"))?;
        std::fs::write(root.join(JOURNAL), JOURNAL_TEXT)?;
        std::fs::write(root.join(ENTRY), ENTRY_TEXT)?;
        // A save would build the journal as a document of its own.
        let builds = cx.update(|cx| crate::settings::get(cx).auto_build_mode);
        cx.update(|cx| {
            crate::settings::update(cx, |settings| {
                settings.auto_build_mode = lattice_settings::AutoBuildMode::Manual
            })
        });
        let result = self.typst_definition_steps(cx, steps, root).await;
        std::fs::remove_file(root.join(JOURNAL)).ok();
        std::fs::remove_file(root.join(ENTRY)).ok();
        std::fs::remove_dir(root.join("entries")).ok();
        cx.update(|cx| crate::settings::update(cx, |settings| settings.auto_build_mode = builds));
        result
    }

    async fn typst_definition_steps(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
    ) -> Result<()> {
        let journal = root.join(JOURNAL);
        let native = self.native(cx)?;
        let active = |cx: &mut AsyncApp| {
            cx.update(|cx| {
                self.shell
                    .read(cx)
                    .active_editor()
                    .map(|editor| editor.read(cx).relative().to_string())
            })
        };

        // F12 with the caret in the path the #include writes.
        let panel = self.open(cx, &journal, Some(1))?;
        self.pause(cx, Duration::from_millis(300)).await;
        let text = cx.update(|cx| panel.read(cx).text_and_caret(cx).0);
        let at = text.find(ENTRY).context("the #include's path")? + 2;
        self.select(cx, &panel, at, at)?;
        let f12 = Keystroke::parse("f12").map_err(|error| anyhow::anyhow!("{error}"))?;
        self.with_window(cx, move |_, window, cx| window.dispatch_keystroke(f12, cx))?;
        self.pause(cx, Duration::from_millis(300)).await;
        let opened = self
            .wait_for(cx, Duration::from_secs(5), |shell, cx| {
                shell
                    .read(cx)
                    .active_editor()
                    .is_some_and(|editor| editor.read(cx).relative() == ENTRY)
            })
            .await;
        steps.check(
            "F12 on the path an #include writes in a Typst file opens that file",
            opened,
            json!({ "opened": active(cx) }),
        );

        // A native ⌘-click on the same path.
        let panel = self.open(cx, &journal, Some(1))?;
        self.pause(cx, Duration::from_millis(300)).await;
        let lattice = cx.update(|cx| panel.read(cx).lattice_editor().clone());
        let (_, rect) = self.text_point(cx, &panel, &lattice, ENTRY, 2).await?;
        native::send_command_click(native, point(rect.left() + px(3.), rect.center().y))?;
        let clicked = self
            .wait_for(cx, Duration::from_secs(5), |shell, cx| {
                shell
                    .read(cx)
                    .active_editor()
                    .is_some_and(|editor| editor.read(cx).relative() == ENTRY)
            })
            .await;
        steps.check(
            "a ⌘-click on the path an #include writes in a Typst file opens that file",
            clicked,
            json!({ "opened": active(cx) }),
        );
        Ok(())
    }
}

/// This file's registration as the e2e module `typst_definition` (`registry.rs`).
pub(super) const MODULE: super::registry::Module = super::registry::Module {
    after: super::registry::After::Terminal,
    rank: 115,
    needs: &[],
    setup: false,
    covers: &[
        "gpui/crates/lattice-editor/src/typst.rs",
        "gpui/crates/lattice-gpui/src/editor_panel/definition.rs",
    ],
    run: |run, cx, steps, fixture| Box::pin(run.typst_definition(cx, steps, &fixture.root)),
};
