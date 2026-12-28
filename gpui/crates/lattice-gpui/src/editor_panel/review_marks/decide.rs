//! Accepting and rejecting whole files from an editor, and taking both back
//! with ⌘Z.
//!
//! Zed's undo history holds the text's transactions alone, so each decision
//! remembers where that history stood when it was made: ⌘Z takes the decision
//! back while it still stands there (nothing typed or undone since), and hands
//! the key to the editor otherwise. A board, sheet or deck has no such
//! history, so its place is the text the decision left.

use std::{cell::RefCell, rc::Rc};

use gpui::{Context, Div, Focusable as _, InteractiveElement as _, Window};
use language::TransactionId;
use lattice_core::project::Authorship;

use super::EditorPanel;
use crate::history::review_mode::{
    diff,
    store::{self, Change, Decision},
};

#[derive(Clone)]
enum Anchor {
    Source(Option<TransactionId>),
    Page(String),
}

/// A decision, as an undo step.
#[derive(Clone)]
pub(super) enum Step {
    /// The base before and after an accept, and who had written the changes.
    Accept {
        before: String,
        after: String,
        authors: Option<Authorship>,
        at: Anchor,
    },
    /// Files a rejection wrote. `own` is this editor's text, which its own
    /// history also has to take back.
    Reject {
        done: Rc<RefCell<Rejected>>,
        at: Anchor,
        own: bool,
    },
}

#[derive(Default)]
pub(super) struct Rejected {
    decisions: Vec<Decision>,
    /// Writes not yet made: ⌘Z waits for them.
    waiting: usize,
}

impl EditorPanel {
    fn review_anchor(&self, cx: &Context<Self>) -> Anchor {
        match self.structured {
            Some(_) => Anchor::Page(self.review_text(cx)),
            None => Anchor::Source(self.undo_top(cx)),
        }
    }

    fn review_stands_at(&self, at: &Anchor, cx: &Context<Self>) -> bool {
        match at {
            Anchor::Source(top) => self.undo_top(cx) == *top,
            Anchor::Page(text) => store::same_content(&self.relative, text, &self.review_text(cx)),
        }
    }

    fn undo_top(&self, cx: &Context<Self>) -> Option<TransactionId> {
        self.buffer
            .read(cx)
            .peek_undo_stack()
            .map(|entry| entry.transaction_id())
    }

    /// Put `next` in place of the text, if it still is `expected`.
    fn review_write(&mut self, expected: &str, next: &str, cx: &mut Context<Self>) -> bool {
        if self.review_text(cx) != expected {
            return false;
        }
        let root = self.project_root(cx);
        store::store(cx).update(cx, |store, _| {
            store.decided(&root, &self.relative, expected, next)
        });
        // A page merges an outside text into its own, which would keep what
        // is being taken out: it is given the text to show instead.
        if let Some(document) = self.structured.clone() {
            document.update(cx, |document, cx| {
                document.replace_source(next.to_string(), cx)
            });
        }
        let edits = diff::edits_between(expected, next);
        self.buffer.update(cx, |buffer, cx| {
            buffer.edit(
                edits.into_iter().map(|edit| (edit.range, edit.insert)),
                None,
                cx,
            );
        });
        self.recompute_review(cx);
        true
    }

    /// Accept or reject all that waits in `paths`, whole files: an open one
    /// in its editor, the rest on disk.
    pub(in crate::editor_panel) fn review_files(
        &mut self,
        paths: Vec<String>,
        accept: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if accept {
            self.review_accept_paths(paths, cx);
        } else {
            self.review_reject_paths(paths, window, cx);
        }
    }

    fn review_accept_paths(&mut self, paths: Vec<String>, cx: &mut Context<Self>) {
        let Some(store) = store::try_store(cx) else {
            return;
        };
        let root = self.project_root(cx);
        let open = store.read(cx).editors_in(&root, Some(cx.entity_id()), cx);
        let mut closed = Vec::new();
        for path in paths {
            let based = store.read(cx).base_for(&root, &path).is_some();
            if based && path == self.relative {
                self.review_accept_all(cx);
                continue;
            }
            match open.iter().find(|(open, _)| *open == path) {
                Some((_, editor)) if based => {
                    editor.update(cx, |editor, cx| editor.review_accept_all(cx))
                }
                _ => closed.push(path),
            }
        }
        store.update(cx, |store, cx| store.accept(&root, &closed, cx));
    }

    /// One decision over all of `paths`, which one ⌘Z here takes back.
    fn review_reject_paths(
        &mut self,
        paths: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(store) = store::try_store(cx) else {
            return;
        };
        let root = self.project_root(cx);
        let open = store.read(cx).editors_in(&root, Some(cx.entity_id()), cx);
        let done = Rc::new(RefCell::new(Rejected::default()));
        let mut own = false;
        let mut closed = Vec::new();
        for mut decision in store.read(cx).rejections(&root, &paths) {
            let here = decision.path == self.relative;
            let editor = open
                .iter()
                .find(|(open, _)| *open == decision.path)
                .map(|(_, editor)| editor.clone());
            let change = store.read(cx).change(&root, &decision.path);
            if change == Some(Change::Edited)
                && let Some(after) = decision.after.clone()
            {
                if here {
                    let before = self.review_text(cx);
                    // The source editor's own history takes this one back.
                    own = self.review_write(&before, &after, cx) && self.structured.is_none();
                    if !own {
                        decision.before = Some(before);
                        done.borrow_mut().decisions.push(decision);
                    }
                    continue;
                }
                if let Some(editor) = editor {
                    let before = editor.read(cx).review_text(cx);
                    if editor.update(cx, |editor, cx| editor.review_write(&before, &after, cx)) {
                        decision.before = Some(before);
                        done.borrow_mut().decisions.push(decision);
                    }
                    continue;
                }
            }
            // What is typed in a new file is saved first, so the Trash holds
            // it too.
            let editor = if here { Some(cx.entity()) } else { editor };
            match editor.filter(|_| change == Some(Change::New)) {
                Some(editor) => {
                    let save = if here {
                        self.save(cx)
                    } else {
                        editor.update(cx, |editor, cx| editor.save(cx))
                    };
                    done.borrow_mut().waiting += 1;
                    let (store, root, done) = (store.clone(), root.clone(), done.clone());
                    cx.spawn(async move |this, cx| {
                        let written = if save.await.unwrap_or(false) {
                            this.update(cx, |_, cx| {
                                store.update(cx, |store, cx| store.write(&root, vec![decision], cx))
                            })
                            .ok()
                        } else {
                            None
                        };
                        let written = match written {
                            Some(written) => written.await,
                            None => Vec::new(),
                        };
                        let mut done = done.borrow_mut();
                        done.decisions.extend(written);
                        done.waiting -= 1;
                    })
                    .detach();
                }
                None => closed.push(decision),
            }
        }
        if !closed.is_empty() {
            done.borrow_mut().waiting += 1;
            let written = store.update(cx, |store, cx| store.write(&root, closed, cx));
            let done = done.clone();
            cx.spawn(async move |_, _| {
                let written = written.await;
                let mut done = done.borrow_mut();
                done.decisions.extend(written);
                done.waiting -= 1;
            })
            .detach();
        }
        let waits = {
            let done = done.borrow();
            done.waiting > 0 || !done.decisions.is_empty()
        };
        if waits {
            let at = self.review_anchor(cx);
            self.review_marks.undo.push(Step::Reject { done, at, own });
            self.review_marks.redo.clear();
        }
        if let Some(focus) = self
            .structured
            .as_ref()
            .and_then(|document| document.read(cx).focus_handle(cx))
        {
            window.focus(&focus, cx);
        } else {
            window.focus(&self.editor.focus_handle(cx), cx);
        }
    }

    /// Accept this file as it is, a new one included.
    pub(in crate::editor_panel) fn review_accept_file(&mut self, cx: &mut Context<Self>) {
        self.review_accept_paths(vec![self.relative.clone()], cx);
        self.sync_review_base(cx);
    }

    /// Reject this whole file: a tracked one goes back to its base, a new one
    /// to the Trash.
    pub(in crate::editor_panel) fn review_reject_file(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.review_reject_paths(vec![self.relative.clone()], window, cx);
    }

    /// Accept every change: the base becomes the text. One undo step.
    pub(in crate::editor_panel) fn review_accept_all(&mut self, cx: &mut Context<Self>) {
        let text = self.review_text(cx);
        self.accept_review_base(text, cx);
    }

    /// Reject every change in the source: the text goes back to the base, one
    /// step of the editor's history.
    pub(crate) fn review_reject_all(&mut self, cx: &mut Context<Self>) {
        if self.drafting(cx) {
            return;
        }
        let Some(base) = self.review_marks.base.clone() else {
            return;
        };
        let text = self.review_text(cx);
        self.review_write(&text, &base, cx);
    }

    /// The writer's accept: the base becomes `base`, one undo step.
    pub(super) fn accept_review_base(&mut self, base: String, cx: &mut Context<Self>) {
        let Some(before) = self.review_marks.base.clone() else {
            return;
        };
        if before == base {
            return;
        }
        let root = self.project_root(cx);
        let authors = store::store(cx)
            .read(cx)
            .authorship(&root, &self.relative)
            .cloned();
        let at = self.review_anchor(cx);
        self.review_marks.undo.push(Step::Accept {
            before,
            after: base.clone(),
            authors,
            at,
        });
        self.review_marks.redo.clear();
        self.store_review_base(base, cx);
        self.recompute_review(cx);
    }

    /// ⌘Z: take back the last decision, while nothing was typed or undone
    /// since it. False hands the key to the editor.
    pub(in crate::editor_panel) fn review_undo(&mut self, cx: &mut Context<Self>) -> bool {
        match self.review_marks.undo.last().cloned() {
            Some(Step::Accept {
                before,
                after,
                authors,
                at,
            }) => {
                if !self.review_stands_at(&at, cx)
                    || self.review_marks.base.as_deref() != Some(after.as_str())
                {
                    return false;
                }
                if let Some(step) = self.review_marks.undo.pop() {
                    self.review_marks.redo.push(step);
                }
                let root = self.project_root(cx);
                store::store(cx).update(cx, |store, cx| {
                    store.set_authorship(&root, &self.relative, authors, cx)
                });
                self.store_review_base(before, cx);
                self.recompute_review(cx);
                true
            }
            Some(Step::Reject { done, at, own }) => {
                if !self.review_stands_at(&at, cx) {
                    return false;
                }
                if done.borrow().waiting > 0 {
                    return true;
                }
                self.review_marks.undo.pop();
                let decisions = std::mem::take(&mut done.borrow_mut().decisions);
                self.review_take_back(decisions, cx);
                // With no rejection of this editor's own to undo, the key is
                // used.
                !own
            }
            None => false,
        }
    }

    fn review_take_back(&mut self, decisions: Vec<Decision>, cx: &mut Context<Self>) {
        let Some(store) = store::try_store(cx) else {
            return;
        };
        let root = self.project_root(cx);
        let open = store.read(cx).editors_in(&root, Some(cx.entity_id()), cx);
        let mut closed = Vec::new();
        for decision in decisions {
            let back = decision.reversed();
            let editor = open
                .iter()
                .find(|(open, _)| *open == back.path)
                .map(|(_, editor)| editor.clone());
            let here = back.path == self.relative;
            let written = match (&back.before, &back.after) {
                (Some(before), Some(after)) if here => Some(self.review_write(before, after, cx)),
                (Some(before), Some(after)) => editor.map(|editor| {
                    editor.update(cx, |editor, cx| editor.review_write(before, after, cx))
                }),
                _ => None,
            };
            match written {
                Some(true) => store.update(cx, |store, cx| {
                    store.set_authorship(&root, &back.path, back.authors, cx)
                }),
                // Edited since: the later text stays.
                Some(false) => {}
                None => closed.push(back),
            }
        }
        if !closed.is_empty() {
            store
                .update(cx, |store, cx| store.write(&root, closed, cx))
                .detach();
        }
    }

    /// ⇧⌘Z: make the accept taken back again, while the text is as it was.
    pub(in crate::editor_panel) fn review_redo(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(Step::Accept {
            before, after, at, ..
        }) = self.review_marks.redo.last().cloned()
        else {
            return false;
        };
        if !self.review_stands_at(&at, cx)
            || self.review_marks.base.as_deref() != Some(before.as_str())
        {
            return false;
        }
        if let Some(step) = self.review_marks.redo.pop() {
            self.review_marks.undo.push(step);
        }
        self.store_review_base(after, cx);
        self.recompute_review(cx);
        true
    }

    /// ⌘Z on a board, sheet or deck, whose pages keep their own history: a
    /// board binds the key, and a web page's arrives as the Edit menu's.
    pub(in crate::editor_panel) fn page_undo(root: Div, cx: &mut Context<Self>) -> Div {
        root.capture_action(cx.listener(|this, _: &editor::actions::Undo, _, cx| {
            if this.review_undo(cx) {
                cx.stop_propagation();
            }
        }))
        .capture_action(cx.listener(
            |this, _: &lattice_board::board::keys::Undo, _, cx| {
                if this.review_undo(cx) {
                    cx.stop_propagation();
                }
            },
        ))
    }
}
