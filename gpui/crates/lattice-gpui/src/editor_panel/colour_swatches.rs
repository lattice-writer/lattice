//! A colour literal's swatch: the small square before `rgb("#FF8800")`, as
//! Tinymist gives VS Code one through `documentColor`. The square is an
//! inline text the adapter paints in the literal's colour
//! (`lattice_editor::inline_texts`), the same one a LaTeX highlight's
//! `\colorbox` shows.

use gpui::Context;
use lattice_editor::inline_texts::InlineText;

use super::EditorPanel;

/// The inline-text layer the swatches live in.
const LAYER: &str = "colour-swatches";

/// How long typing pauses before the swatches are found again, as a LaTeX
/// source's highlights are.
const SETTLE: std::time::Duration = std::time::Duration::from_millis(150);

impl EditorPanel {
    /// Find the swatches again once typing pauses; until then each one
    /// stays before its literal as the text moves.
    pub(super) fn colour_swatches_edited(&mut self, cx: &mut Context<Self>) {
        if !lattice_core::project::is_typst_path(self.relative()) {
            return;
        }
        self._swatches = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SETTLE).await;
            this.update(cx, |this, cx| this.refresh_colour_swatches(cx))
                .ok();
        }));
    }

    /// Show a swatch before every hex colour literal in a Typst source, and
    /// take them away from any other file.
    pub(crate) fn refresh_colour_swatches(&mut self, cx: &mut Context<Self>) {
        let swatches = if lattice_core::project::is_typst_path(self.relative()) {
            let text = self.editor().read(cx).buffer().read(cx).snapshot(cx).text();
            lattice_editor::typst::colour_swatches(&text)
                .into_iter()
                .map(|(offset, color)| InlineText::swatch(offset, color))
                .collect()
        } else {
            Vec::new()
        };
        self.lattice.update(cx, |lattice, cx| {
            lattice.set_inline_texts(LAYER, swatches, cx)
        });
    }
}
