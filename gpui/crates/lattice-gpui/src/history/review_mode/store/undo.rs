//! Rejections, kept for their undo per project rather than per editor: the
//! tab of a new file closes as the file goes to the Trash, and the rejection
//! must still be one ⌘Z away.
//!
//! A decision is its own record of what each file held afterwards, so it is
//! taken back only while every file still holds that.

use crate::leave::permit_or_say;
use lattice_editor::write::{Permit, same_file};
use std::{cell::RefCell, path::Path, rc::Rc};

use gpui::{App, EntityId};
use language::TransactionId;
use lattice_i18n::t;

use super::{Change, Decision, ReviewModes, report, same_content, try_store};

const REMEMBERED: usize = 32;

/// What one rejection wrote.
#[derive(Default)]
pub struct Rejected {
    pub decisions: Vec<Decision>,
    /// Writes not yet made.
    pub waiting: usize,
    /// ⌘Z took it back; what was still being written then goes back as it
    /// ends.
    pub undone: bool,
}

#[derive(Clone)]
pub struct Rejection {
    /// The file whose editor made it, and that editor.
    pub origin: String,
    pub editor: EntityId,
    /// Where that editor's own undo history stood, if it has one.
    pub at: Option<Option<TransactionId>>,
    /// That editor's text is one of the decisions, made in its own history.
    pub own: bool,
    pub made: Rc<RefCell<Rejected>>,
    /// Orders it among the other decisions.
    pub seq: u64,
}

impl ReviewModes {
    /// What `path` holds, as tracking last saw it: nothing once deleted.
    pub fn holds(&self, root: &Path, path: &str) -> Option<String> {
        if self.change(root, path) == Some(Change::Deleted) {
            return None;
        }
        let seen = self
            .authorship(root, path)
            .map(|authorship| authorship.seen.clone());
        seen.or_else(|| self.on(root)?.bases.get(path).cloned())
    }

    pub fn next_sequence(&mut self) -> u64 {
        self.sequence += 1;
        self.sequence
    }

    pub fn remember(&mut self, root: &Path, rejection: Rejection) {
        if let Some(review) = self.projects.get_mut(root) {
            if review.rejections.len() == REMEMBERED {
                review.rejections.remove(0);
            }
            review.rejections.push(rejection);
        }
    }

    /// The newest rejection ⌘Z may take back from `here` (a file and its
    /// editor; none outside any editor): one made there, or one whose own
    /// editor is gone.
    pub fn latest_rejection(
        &self,
        root: &Path,
        here: Option<(&str, EntityId)>,
        cx: &App,
    ) -> Option<Rejection> {
        let open = self.editors_in(root, here.map(|(_, editor)| editor), cx);
        self.on(root)?
            .rejections
            .iter()
            .rev()
            .find(|rejection| {
                here.is_some_and(|(path, _)| rejection.origin == path)
                    || !open.iter().any(|(path, _)| *path == rejection.origin)
            })
            .cloned()
    }

    /// Whether nothing was typed anywhere in the project since `seq`.
    pub fn untouched_since(&self, root: &Path, seq: u64) -> bool {
        self.on(root).is_some_and(|review| review.typed_at < seq)
    }

    pub fn still_holds(&self, root: &Path, decision: &Decision) -> bool {
        match (&decision.after, self.holds(root, &decision.path)) {
            (Some(after), Some(now)) => same_content(&decision.path, after, &now),
            (after, now) => after.is_none() && now.is_none(),
        }
    }

    pub fn drop_rejection(&mut self, root: &Path, seq: u64) {
        if let Some(review) = self.projects.get_mut(root) {
            review.rejections.retain(|rejection| rejection.seq != seq);
        }
    }
}

/// Leave for a rejection, or its undo, to write `decisions`, or a notice
/// saying why not.
pub fn decisions_permit(root: &Path, decisions: &[Decision], cx: &mut App) -> Option<Permit> {
    let written: Vec<_> = decisions.iter().map(|one| root.join(&one.path)).collect();
    let touches = move |file: &Path| written.iter().any(|path| same_file(path, file));
    permit_or_say(root, touches, cx)
}

/// Take `decisions` back: in the editors open on their files (but `except`,
/// which is being updated and sees to its own), else on disk.
pub fn take_back(root: &Path, decisions: Vec<Decision>, except: Option<EntityId>, cx: &mut App) {
    let Some(store) = try_store(cx) else {
        return;
    };
    let open = store.read(cx).editors_in(root, except, cx);
    let mut closed = Vec::new();
    for decision in decisions {
        let back = decision.reversed();
        let editor = open.iter().find(|(path, _)| *path == back.path);
        match (editor, &back.before, &back.after) {
            (Some((_, editor)), Some(before), Some(after)) => {
                if editor.update(cx, |editor, cx| editor.review_write(before, after, cx)) {
                    store.update(cx, |store, cx| {
                        store.set_authorship(root, &back.path, back.authors, cx)
                    });
                } else {
                    report(
                        &t!(
                            "{path} changed since, so its rejection was not undone.",
                            path = &back.path
                        ),
                        cx,
                    );
                }
            }
            _ => closed.push(back),
        }
    }
    if !closed.is_empty() {
        store
            .update(cx, |store, cx| store.write(root, closed, cx))
            .detach();
    }
}

/// One of the writes `made` waits for ended, with `written`.
pub fn settle(root: &Path, made: &RefCell<Rejected>, written: Vec<Decision>, cx: &mut App) {
    let mut done = made.borrow_mut();
    done.waiting -= 1;
    if !done.undone {
        done.decisions.extend(written);
        return;
    }
    drop(done);
    take_back(root, written, None, cx);
}

/// ⌘Z with no editor to take it: the newest rejection, while nothing has
/// been typed since.
pub fn undo_orphan(root: &Path, cx: &mut App) {
    let Some(store) = try_store(cx) else {
        return;
    };
    let read = store.read(cx);
    let Some(rejection) = read.latest_rejection(root, None, cx) else {
        return;
    };
    let decisions = rejection.made.borrow().decisions.clone();
    if !read.untouched_since(root, rejection.seq)
        || !decisions.iter().all(|one| read.still_holds(root, one))
    {
        return;
    }
    // Before the rejection is dropped, so ⌘Z still has it after the draft.
    if decisions_permit(root, &decisions, cx).is_none() {
        return;
    }
    rejection.made.borrow_mut().undone = true;
    store.update(cx, |store, _| store.drop_rejection(root, rejection.seq));
    take_back(root, decisions, None, cx);
}
