//! What a host puts in the completion menu and reads back from it
//! (the provider itself is `completion.rs`).

use std::rc::Rc;

use gpui::SharedString;

use super::LatticeEditor;
use crate::completion::CompletionSource;

impl LatticeEditor {
    pub fn add_completion_source(&mut self, source: Rc<dyn CompletionSource>) {
        self.sources.borrow_mut().push(source);
    }

    /// The labels the completion menu was last given, in order.
    pub fn offered_completions(&self) -> Vec<SharedString> {
        self.offered.borrow().clone()
    }
}
