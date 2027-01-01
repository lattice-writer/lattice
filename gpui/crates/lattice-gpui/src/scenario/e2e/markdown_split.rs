//! The e2e checks of a Markdown file's Split chrome
//! (`editor_panel/views.rs`): its divider, focused, moves 3% with each
//! arrow key within its 20–80% range (`nudgeSplit`).

#![cfg(target_os = "macos")]

use anyhow::Result;
use gpui::{AsyncApp, Entity, px};
use serde_json::json;

use super::{Run, Steps};
use crate::{
    editor_panel::{DocumentView, EditorPanel},
    settings,
};

/// A window wide enough for the split's columns to sit side by side.
pub(super) const WIDE_WINDOW: f32 = 1600.;

impl Run {
    pub(super) async fn markdown_split_divider(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        panel: &Entity<EditorPanel>,
    ) -> Result<()> {
        let before = cx.update(|cx| crate::editor_panel::views::split_ratio(cx));
        let focus = panel.clone();
        // A narrow editor panel stacks the split, with no divider to move.
        let window_size = self.with_window(cx, |_, window, _| window.viewport_size())?;
        let height = f32::from(window_size.height);
        self.resize_to(cx, WIDE_WINDOW, height).await?;
        self.with_window(cx, move |_, window, cx| {
            focus.update(cx, |panel, cx| panel.focus_split_divider(window, cx));
            for key in ["right", "right", "left"] {
                window.dispatch_keystroke(gpui::Keystroke::parse(key).expect("a key"), cx);
            }
        })?;
        let after = cx.update(|cx| crate::editor_panel::views::split_ratio(cx));
        let moved = ((after - before) - 0.03).abs() < 1e-4 || (after - 0.8).abs() < 1e-4;
        // Back where it was, for the checks after.
        cx.update(|cx| crate::editor_panel::views::set_split_ratio(before, cx));
        self.resize_to(cx, f32::from(window_size.width), height)
            .await?;
        steps.check(
            "Split's divider, focused, moves 3% with each arrow key",
            moved,
            json!({ "before": before, "after": after }),
        );
        self.markdown_view_kept(cx, steps, panel).await
    }

    /// A view chosen for Markdown is in the settings file, which is where
    /// the next launch reads it from (a Markdown file's view outlasts the
    /// session, LATT-139).
    pub(super) async fn markdown_view_kept(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        panel: &Entity<EditorPanel>,
    ) -> Result<()> {
        let file = std::env::temp_dir().join(format!(
            "lattice-gpui-e2e-markdown-view-{}.json",
            std::process::id()
        ));
        let was = cx.update(|cx| {
            let was = settings::get(cx).clone();
            settings::use_file(file.clone(), cx);
            was
        });
        let before = cx.update(|cx| panel.read(cx).document_view());
        for view in [DocumentView::Source, DocumentView::Preview] {
            let panel = panel.clone();
            self.with_window(cx, move |_, window, cx| {
                panel.update(cx, |panel, cx| panel.set_document_view(view, window, cx))
            })?;
        }
        let saved = lattice_settings::read(&file).map(|settings| settings.markdown_view);
        if let Some(view) = before {
            let panel = panel.clone();
            self.with_window(cx, move |_, window, cx| {
                panel.update(cx, |panel, cx| panel.set_document_view(view, window, cx))
            })?;
        }
        cx.update(|cx| settings::update(cx, |settings| *settings = was));
        steps.check(
            "the view chosen for a Markdown file is in the settings file, where the next launch reads it",
            saved == Some(lattice_settings::MarkdownView::Preview),
            json!({ "saved": saved.map(lattice_settings::Choice::tag) }),
        );
        Ok(())
    }
}
