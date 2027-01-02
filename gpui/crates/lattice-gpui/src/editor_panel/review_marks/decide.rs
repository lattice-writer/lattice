//! Accepting and rejecting whole files from an editor, and taking both back
//! with ⌘Z.
//!
//! An accept is this editor's own step. Zed's undo history holds the text's
//! transactions alone, so the step remembers where that history stood when it
//! was made: ⌘Z takes the decision back while it still stands there, and
//! hands the key to the editor otherwise. A rejection is kept by the store
//! (`store/undo.rs`), since it can outlive the editor that made it.

use lattice_editor::write;
use std::{cell::RefCell, rc::Rc};

use gpui::{Context, Div, Focusable as _, InteractiveElement as _, Window};
use language::TransactionId;
use lattice_core::project::Authorship;
use lattice_i18n::t;

use super::EditorPanel;
use crate::history::review_mode::{
    diff,
    store::{self, Change, Rejected, Rejection, Source},
};

#[derive(Clone)]
enum Anchor {
    Source(Option<TransactionId>),
    Page(String),
}

/// An accept, as an undo step: the base before and after it, and who had
/// written the changes.
#[derive(Clone)]
pub(super) struct Accepted {
    before: String,
    after: String,
    authors: Option<Authorship>,
    at: Anchor,
    seq: u64,
    counted_overleaf_accept: bool,
    was_agent: bool,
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

    /// Put `next` in place of the text, if it still holds `expected`.
    pub(crate) fn review_write(
        &mut self,
        expected: &str,
        next: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        let now = self.review_text(cx);
        if !store::same_content(&self.relative, expected, &now) {
            return false;
        }
        let Some(pass) = self.pass(cx) else {
            return false;
        };
        let root = self.project_root(cx);
        store::store(cx).update(cx, |store, _| {
            store.decided(&root, &self.relative, &now, next)
        });
        // A page merges an outside text into its own, which would keep what
        // is being taken out: it is given the text to show instead.
        if let Some(document) = self.structured.clone() {
            document.update(cx, |document, cx| {
                document.replace_source(next.to_string(), cx)
            });
        }
        let edits = diff::edits_between(&now, next);
        self.buffer.update(cx, |buffer, cx| {
            write::buffer::edit(
                &pass,
                buffer,
                edits.into_iter().map(|edit| (edit.range, edit.insert)),
                cx,
            );
        });
        // A closed file's write tells the Agent panel from the store; this
        // one is saved by its editor.
        crate::agent::host_writes::note(&root, [self.relative.clone()], cx);
        // Told now, so what comes next acts on the text as decided.
        self.review_seen(next, Source::Decision, cx);
        self.recompute_review(cx);
        true
    }

    /// Accept or reject all that waits in the files listed, each at the
    /// version the writer was shown: if one has moved on, nothing is decided.
    pub(crate) fn review_files(
        &mut self,
        shown: Vec<(String, u64)>,
        accept: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(store) = store::try_store(cx) else {
            return;
        };
        let root = self.project_root(cx);
        let moved_on =
            |(path, version): &(String, u64)| store.read(cx).version(&root, path) != *version;
        if shown.iter().any(moved_on) {
            self.review_outdated(cx);
            return;
        }
        let paths = shown.into_iter().map(|(path, _)| path).collect();
        if accept {
            self.review_accept_paths(paths, cx);
        } else {
            self.review_reject_paths(paths, window, cx);
        }
    }

    fn review_outdated(&mut self, cx: &mut Context<Self>) {
        let root = self.project_root(cx);
        let notice = t!("Files changed since they were listed. Check them again.");
        store::store(cx).update(cx, |store, cx| {
            store.set_notice(&root, Some(notice.into()), cx)
        });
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
        let decisions = store.read(cx).rejections(&root, &paths);
        if store::decisions_permit(&root, &decisions, cx).is_none() {
            return;
        }
        for decision in decisions {
            let here = decision.path == self.relative;
            let editor = open
                .iter()
                .find(|(open, _)| *open == decision.path)
                .map(|(_, editor)| editor.clone());
            let change = store.read(cx).change(&root, &decision.path);
            if change == Some(Change::Edited)
                && (here || editor.is_some())
                && let (Some(before), Some(after)) = (&decision.before, &decision.after)
            {
                let written = match &editor {
                    Some(editor) if !here => {
                        editor.update(cx, |editor, cx| editor.review_write(before, after, cx))
                    }
                    _ => self.review_write(before, after, cx),
                };
                if written {
                    // The source editor's own history takes this one back.
                    own |= here && self.structured.is_none();
                    done.borrow_mut().decisions.push(decision);
                } else {
                    self.review_outdated(cx);
                }
                continue;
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
                        cx.update(|cx| store::settle(&root, &done, written, cx));
                    })
                    .detach();
                }
                None => closed.push(decision),
            }
        }
        if !closed.is_empty() {
            done.borrow_mut().waiting += 1;
            let written = store.update(cx, |store, cx| store.write(&root, closed, cx));
            let (root, done) = (root.clone(), done.clone());
            cx.spawn(async move |_, cx| {
                let written = written.await;
                cx.update(|cx| store::settle(&root, &done, written, cx));
            })
            .detach();
        }
        let waits = {
            let done = done.borrow();
            done.waiting > 0 || !done.decisions.is_empty()
        };
        if waits {
            let at = self.structured.is_none().then(|| self.undo_top(cx));
            let rejection = Rejection {
                origin: self.relative.clone(),
                editor: cx.entity_id(),
                at,
                own,
                made: done,
                seq: store.update(cx, |store, _| store.next_sequence()),
            };
            store.update(cx, |store, _| store.remember(&root, rejection));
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
    pub(crate) fn review_reject_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.review_reject_paths(vec![self.relative.clone()], window, cx);
    }

    /// Accept every change: the base becomes the text. One undo step.
    pub(in crate::editor_panel) fn review_accept_all(&mut self, cx: &mut Context<Self>) {
        let text = self.review_text(cx);
        let root = self.project_root(cx);
        let was_agent = store::store(cx)
            .read(cx)
            .agent_pending_paths(&root)
            .contains(&self.relative);
        self.accept_review_base(text, was_agent, cx);
    }

    /// Reject every change in the source: the text goes back to the base, one
    /// step of the editor's history.
    pub(crate) fn review_reject_all(&mut self, cx: &mut Context<Self>) {
        let Some(base) = self.review_marks.base.clone() else {
            return;
        };
        let text = self.review_text(cx);
        self.review_write(&text, &base, cx);
    }

    /// The writer's accept: the base becomes `base`, one undo step.
    pub(super) fn accept_review_base(
        &mut self,
        base: String,
        was_agent: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(before) = self.review_marks.base.clone() else {
            return;
        };
        if before.as_ref() == base.as_str() {
            return;
        }
        let root = self.project_root(cx);
        let counted_overleaf_accept = store::store(cx).update(cx, |store, _| {
            store.note_local_accept(&root, &self.relative, was_agent)
        });
        let authors = store::store(cx)
            .read(cx)
            .authorship(&root, &self.relative)
            .cloned();
        let at = self.review_anchor(cx);
        let seq = store::store(cx).update(cx, |store, _| store.next_sequence());
        self.review_marks.undo.push(Accepted {
            before: before.to_string(),
            after: base.clone(),
            authors,
            at,
            seq,
            counted_overleaf_accept,
            was_agent,
        });
        self.review_marks.redo.clear();
        self.store_review_base(base, cx);
        self.recompute_review(cx);
    }

    /// ⌘Z: take back the last decision, while nothing was typed or undone
    /// since it. False hands the key to the editor.
    pub(in crate::editor_panel) fn review_undo(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(store) = store::try_store(cx) else {
            return false;
        };
        let root = self.project_root(cx);
        let here = (self.relative.as_str(), cx.entity_id());
        let rejection = store.read(cx).latest_rejection(&root, Some(here), cx);
        let accepted = self.review_marks.undo.last().map(|accept| accept.seq);
        rejection
            .filter(|rejection| accepted.is_none_or(|seq| rejection.seq > seq))
            .and_then(|rejection| self.review_undo_rejection(rejection, cx))
            .unwrap_or_else(|| self.review_undo_accept(cx))
    }

    fn review_undo_accept(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(accept) = self.review_marks.undo.last().cloned() else {
            return false;
        };
        if !self.review_stands_at(&accept.at, cx)
            || self.review_marks.base.as_deref() != Some(accept.after.as_str())
        {
            return false;
        }
        self.review_marks.undo.pop();
        self.review_marks.redo.push(accept.clone());
        let root = self.project_root(cx);
        store::store(cx).update(cx, |store, cx| {
            if accept.counted_overleaf_accept {
                store.undo_local_accept(&root, &self.relative, accept.was_agent);
            }
            store.set_authorship(&root, &self.relative, accept.authors, cx)
        });
        self.store_review_base(accept.before, cx);
        self.recompute_review(cx);
        true
    }

    /// Whether the key was used; none when this rejection cannot be taken
    /// back from here as things are.
    fn review_undo_rejection(
        &mut self,
        rejection: Rejection,
        cx: &mut Context<Self>,
    ) -> Option<bool> {
        let store = store::try_store(cx)?;
        let root = self.project_root(cx);
        let same = rejection.editor == cx.entity_id() && rejection.origin == self.relative;
        let stands = match &rejection.at {
            Some(at) if same => self.undo_top(cx) == *at,
            _ => store.read(cx).untouched_since(&root, rejection.seq),
        };
        if !stands {
            return None;
        }
        let (decisions, waiting) = {
            let made = rejection.made.borrow();
            (made.decisions.clone(), made.waiting > 0)
        };
        let held = decisions
            .iter()
            .all(|one| store.read(cx).still_holds(&root, one));
        if (decisions.is_empty() && !waiting) || !held {
            return None;
        }
        // Before the rejection is dropped, so ⌘Z still has it after the draft.
        if store::decisions_permit(&root, &decisions, cx).is_none() {
            return Some(true);
        }
        rejection.made.borrow_mut().undone = true;
        store.update(cx, |store, _| store.drop_rejection(&root, rejection.seq));
        // This editor's own history takes its text back.
        let native = rejection.own && same;
        let mut rest = Vec::new();
        for decision in decisions {
            if decision.path != self.relative {
                rest.push(decision);
                continue;
            }
            let back = decision.reversed();
            match (&back.before, &back.after) {
                (Some(before), Some(after)) => {
                    if native || self.review_write(before, after, cx) {
                        store.update(cx, |store, cx| {
                            store.set_authorship(&root, &back.path, back.authors, cx)
                        });
                    }
                }
                _ => rest.push(decision),
            }
        }
        store::take_back(&root, rest, Some(cx.entity_id()), cx);
        Some(!native)
    }

    /// ⇧⌘Z: make the accept taken back again, while the text is as it was.
    pub(in crate::editor_panel) fn review_redo(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(mut accept) = self.review_marks.redo.last().cloned() else {
            return false;
        };
        if !self.review_stands_at(&accept.at, cx)
            || self.review_marks.base.as_deref() != Some(accept.before.as_str())
        {
            return false;
        }
        let root = self.project_root(cx);
        accept.counted_overleaf_accept = store::store(cx).update(cx, |store, _| {
            store.note_local_accept(&root, &self.relative, accept.was_agent)
        });
        self.review_marks.redo.pop();
        self.review_marks.undo.push(accept.clone());
        self.store_review_base(accept.after, cx);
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
