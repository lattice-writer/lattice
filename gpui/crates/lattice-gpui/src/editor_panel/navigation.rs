//! Where the source goes: to a line (an outline entry, a search hit, a build
//! error) and to the find bar over it (⌘F and the strip's Find).

use editor::{SelectionEffects, scroll::Autoscroll};
use gpui::{Context, Focusable as _, Window};
use language::Point;
use zed_actions::buffer_search::Deploy;

use super::{EditorPanel, attention};

impl EditorPanel {
    /// Put the cursor at the start of the 1-based `line` and scroll it to the
    /// middle of the editor.
    pub fn go_to_line(&mut self, line: u32, window: &mut Window, cx: &mut Context<Self>) {
        // Markdown's Preview is its visual editor, which takes the jump, as
        // a .tex file's Visual view does.
        if let Some(document) = self
            .jumps_in_preview()
            .or_else(|| self.jumps_in_latex_visual(cx))
        {
            document.update(cx, |document, cx| document.reveal_line(line, cx));
            if let Some(focus) = document.read(cx).focus_handle(cx) {
                window.focus(&focus, cx);
            }
            return;
        }
        let point = Point::new(line.saturating_sub(1), 0);
        self.sync_wrote(cx);
        self.editor.update(cx, |editor, cx| {
            editor.change_selections(
                SelectionEffects::scroll(Autoscroll::center()),
                window,
                cx,
                |selections| selections.select_ranges([point..point]),
            );
        });
        attention::flash(&self.editor, point.row, cx);
        window.focus(&self.editor.focus_handle(cx), cx);
    }

    /// ⌘F / Ctrl+F and the strip's Find: the find bar over the source, or
    /// the Visual page's own search panel.
    pub(super) fn deploy_search(
        &mut self,
        _: &Deploy,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.find_in_latex_visual("open", window, cx) {
            return;
        }
        self.find_bar.update(cx, |bar, cx| bar.open(window, cx));
        cx.notify();
    }
}
