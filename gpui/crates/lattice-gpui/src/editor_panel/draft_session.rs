//! Timed drafting on one file: write forward until the time is up. The lock
//! and the only way to type are `lattice_editor::draft`; here are the keys
//! that must still write (Enter, Paste, the LaTeX pair) and the session.

use gpui::{Context, Focusable as _, InteractiveElement as _, Window};
use lattice_editor::draft::DraftGate;

use super::{EditorPanel, latex_input};

impl EditorPanel {
    /// Registered before the panel's other handlers of these actions, which
    /// would write around the gate.
    pub(super) fn draft_actions(element: gpui::Div, cx: &mut Context<Self>) -> gpui::Div {
        element
            .capture_action(
                cx.listener(|this, _: &editor::actions::Newline, window, cx| {
                    this.type_into_draft(window, cx, |gate, window, cx| gate.newline(window, cx));
                }),
            )
            .capture_action(
                cx.listener(|this, _: &latex_input::LatexNewline, window, cx| {
                    this.type_into_draft(window, cx, |gate, window, cx| gate.newline(window, cx));
                }),
            )
            .capture_action(
                cx.listener(|this, _: &latex_input::TypeDollar, window, cx| {
                    this.type_into_draft(window, cx, |gate, window, cx| {
                        gate.insert("$", window, cx)
                    });
                }),
            )
            .capture_action(cx.listener(|this, _: &editor::actions::Paste, window, cx| {
                let text = cx.read_from_clipboard().and_then(|item| item.text());
                this.type_into_draft(window, cx, |gate, window, cx| {
                    if let Some(text) = &text {
                        gate.insert(text, window, cx);
                    }
                });
            }))
    }

    /// While a draft runs and its editor has the keyboard, the action is
    /// `write`'s alone.
    fn type_into_draft(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        write: impl FnOnce(&mut DraftGate, &mut Window, &mut Context<DraftGate>),
    ) {
        let Some(gate) = self.lattice.read(cx).draft().cloned() else {
            return;
        };
        if self.editor.focus_handle(cx).is_focused(window) {
            gate.update(cx, |gate, cx| write(gate, window, cx));
            cx.stop_propagation();
        }
    }

    pub(crate) fn start_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.lattice
            .update(cx, |lattice, cx| lattice.start_draft(window, cx));
        window.focus(&self.editor.focus_handle(cx), cx);
    }

    /// End the draft and give back what was written.
    pub(crate) fn finish_draft(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        self.lattice
            .update(cx, |lattice, cx| lattice.finish_draft(window, cx))
    }
}
