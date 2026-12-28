//! What a sync wrote is a co-author's, not the writer's to review: each
//! file's original moves with it.

use std::path::Path;

use gpui::{App, Context};
use lattice_core::git::bridge::Written;

use super::{Change, ReviewModes, Source, diff, editor_text, try_store};

impl ReviewModes {
    /// A co-author's edits took `path` from `before` to `after` on disk: its
    /// base moves with them. What the disk holds since is read as anyone's.
    pub fn advance(
        &mut self,
        root: &Path,
        path: &str,
        before: &str,
        after: &str,
        cx: &mut Context<Self>,
    ) {
        let Some(base) = self.base_for(root, path) else {
            return;
        };
        let (before, after) = (editor_text(before), editor_text(after));
        if before == after {
            return;
        }
        let (base, _) = diff::base_after(&base, &before, &after);
        if self.holds(root, path).as_deref() == Some(before.as_str()) {
            self.observe(root, path, &after, Source::Coauthor, cx);
        }
        self.set_base(root, path, base, cx);
        self.reconcile(root, Some(vec![path.to_string()]), cx);
    }

    /// A sync carried co-authors' renames here, as (from, to): originals go
    /// along, even when the watcher has already read the old name as deleted
    /// and the new one as made.
    fn carried(&mut self, root: &Path, renamed: &[(String, String)], cx: &mut Context<Self>) {
        if renamed.is_empty() {
            return;
        }
        if let Some(review) = self.projects.get_mut(root) {
            for (from, to) in renamed {
                // Not yet followed: what was read at `to` gives way.
                if review.bases.contains_key(from) {
                    review.changes.remove(to);
                    review.authors.remove(to);
                    if review.changes.get(from) == Some(&Change::Deleted) {
                        review.changes.remove(from);
                    }
                }
            }
        }
        self.moved(root, renamed, cx);
    }
}

/// After an Overleaf sync: move each carried rename's original along, then the
/// base of every file it pulled, merged or deleted by what it `written`
/// (`afterSync`). A file that was not there before is the co-author's whole:
/// it comes in as its base.
pub fn after_sync(root: &Path, renamed: &[(String, String)], written: &Written, cx: &mut App) {
    let Some(store) = try_store(cx) else {
        return;
    };
    store.update(cx, |store, cx| {
        store.carried(root, renamed, cx);
        for (path, (before, after)) in written {
            match (before, after) {
                (Some(before), Some(after)) => store.advance(root, path, before, after, cx),
                (None, Some(after)) => {
                    store.set_base(root, path, editor_text(after), cx);
                    store.reconcile(root, Some(vec![path.clone()]), cx);
                }
                (_, None) if !root.join(path).exists() => store.forget(root, path, cx),
                (_, None) => {}
            }
        }
        for (_, to) in renamed {
            if !written.contains_key(to) {
                store.reconcile(root, Some(vec![to.clone()]), cx);
            }
        }
    });
}
