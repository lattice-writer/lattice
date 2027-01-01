//! What a host puts in the completion menu and when the menu opens
//! (the provider itself is `completion.rs`).

use std::rc::Rc;

use gpui::{Context, SharedString};

use super::LatticeEditor;
use crate::completion::CompletionSource;

impl LatticeEditor {
    pub fn add_completion_source(&mut self, source: Rc<dyn CompletionSource>) {
        self.sources.borrow_mut().push(source);
    }

    /// Whether typing opens the completion menu. Off leaves it to
    /// `ShowCompletions` (⌃Space, and ⌥Esc on macOS), after which typing still narrows it.
    pub fn set_completes_on_typing(&mut self, on: bool, cx: &mut Context<Self>) {
        self.asked_only.set(!on);
        self.editor.update(cx, |editor, _| {
            // `None` is Zed's own language setting, on by default.
            editor.set_show_completions_on_input((!on).then_some(false));
        });
    }

    /// The labels the completion menu was last given, in order.
    pub fn offered_completions(&self) -> Vec<SharedString> {
        self.offered.borrow().clone()
    }
}
