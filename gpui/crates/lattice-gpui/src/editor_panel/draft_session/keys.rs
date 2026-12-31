//! The panel's keys while a draft runs: the ones that still write go through
//! the gate, and the ones that would change written text say why they do
//! nothing.

use gpui::{Context, Focusable as _, InteractiveElement as _, Window};
use lattice_editor::draft::DraftGate;

use super::{EditorPanel, NOTICE, State};
use crate::editor_panel::latex_input;

#[derive(Clone, Copy)]
pub(crate) enum Refused {
    Delete,
    Cut,
    Undo,
}

/// Capture each action, so it never reaches what would write around the gate.
macro_rules! refuse {
    ($element:ident, $cx:ident, $refused:expr, $($action:ty),+) => {
        $element$(.capture_action($cx.listener(|this, _: &$action, window, cx| {
            this.refuse($refused, window, cx)
        })))+
    };
}

impl EditorPanel {
    /// Registered before the panel's other handlers of these actions, which
    /// would write around the gate.
    pub(in crate::editor_panel) fn draft_actions(
        element: gpui::Div,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        use editor::actions as zed;
        let element = element
            .capture_action(cx.listener(|this, _: &zed::Newline, window, cx| {
                this.type_into_draft(window, cx, |gate, window, cx| gate.newline(window, cx));
            }))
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
            .capture_action(
                cx.listener(|this, action: &zed::ConfirmCompletion, window, cx| {
                    this.type_into_draft(window, cx, |gate, window, cx| {
                        gate.accept_completion(action.item_ix, window, cx)
                    });
                }),
            )
            .capture_action(
                cx.listener(|this, action: &zed::ComposeCompletion, window, cx| {
                    this.type_into_draft(window, cx, |gate, window, cx| {
                        gate.accept_completion(action.item_ix, window, cx)
                    });
                }),
            )
            .capture_action(
                cx.listener(|this, _: &zed::ConfirmCompletionInsert, window, cx| {
                    this.type_into_draft(window, cx, |gate, window, cx| {
                        gate.accept_completion(None, window, cx)
                    });
                }),
            )
            .capture_action(
                cx.listener(|this, _: &zed::ConfirmCompletionReplace, window, cx| {
                    this.type_into_draft(window, cx, |gate, window, cx| {
                        gate.accept_completion(None, window, cx)
                    });
                }),
            )
            .capture_action(cx.listener(|this, _: &zed::Paste, window, cx| {
                // A figure's paste is the panel's next handler's, which has
                // it refused with the reason; its plain text would go into
                // the draft here.
                if this.pastes_editable_figure().is_some() || this.pastes_image(cx) {
                    return;
                }
                let text = cx.read_from_clipboard().and_then(|item| item.text());
                this.type_into_draft(window, cx, |gate, window, cx| {
                    if let Some(text) = &text {
                        gate.insert(text, window, cx);
                    }
                });
            }));
        let element = refuse!(
            element,
            cx,
            Some(Refused::Delete),
            zed::Backspace,
            zed::Delete,
            zed::DeleteToPreviousWordStart,
            zed::DeleteToNextWordEnd,
            zed::DeleteToBeginningOfLine,
            zed::DeleteToEndOfLine,
            zed::DeleteLine
        );
        let element = refuse!(
            element,
            cx,
            Some(Refused::Cut),
            zed::Cut,
            zed::CutToEndOfLine,
            zed::KillRingCut
        );
        let element = refuse!(element, cx, Some(Refused::Undo), zed::Undo, zed::Redo);
        refuse!(
            element,
            cx,
            None,
            zed::Tab,
            zed::Backtab,
            // Zed's word list replaces the typed word.
            zed::ShowWordCompletions,
            zed::NewlineAbove,
            zed::NewlineBelow
        )
    }

    fn draft_has_keyboard(&self, window: &Window, cx: &mut Context<Self>) -> bool {
        self.drafting(cx) && self.editor.focus_handle(cx).is_focused(window)
    }

    /// While a draft runs and its editor has the keyboard, the action is
    /// `write`'s alone.
    fn type_into_draft(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        write: impl FnOnce(&mut DraftGate, &mut Window, &mut Context<DraftGate>),
    ) {
        if !self.draft_has_keyboard(window, cx) {
            return;
        }
        if let Some(gate) = self.draft_gate(cx) {
            gate.update(cx, |gate, cx| write(gate, window, cx));
            cx.stop_propagation();
        }
    }

    /// Whether the status bar is saying why a key did nothing.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub(crate) fn draft_is_refusing(&self) -> bool {
        matches!(&self.draft_session.state, State::Running(running) if running.notice.is_some())
    }

    /// Keep the notice up for a scenario's picture, which can take longer to
    /// capture than the notice lasts.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub(crate) fn hold_draft_notice(&mut self) {
        if let State::Running(running) = &mut self.draft_session.state
            && let Some((_, fade)) = &mut running.notice
        {
            *fade = gpui::Task::ready(());
        }
    }

    fn refuse(&mut self, refused: Option<Refused>, window: &mut Window, cx: &mut Context<Self>) {
        if !self.draft_has_keyboard(window, cx) {
            return;
        }
        cx.stop_propagation();
        if let Some(refused) = refused {
            self.say_refused(refused, cx);
        }
    }

    /// Say in the status bar why nothing happened.
    pub(super) fn say_refused(&mut self, refused: Refused, cx: &mut Context<Self>) {
        if let State::Running(running) = &mut self.draft_session.state {
            let fade = cx.spawn(async move |this, cx| {
                cx.background_executor().timer(NOTICE).await;
                this.update(cx, |this, cx| {
                    if let State::Running(running) = &mut this.draft_session.state {
                        running.notice = None;
                        cx.notify();
                    }
                })
                .ok();
            });
            running.notice = Some((refused, fade));
            cx.notify();
        }
    }
}
