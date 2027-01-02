//! What a sync or a Git merge wrote is a co-author's, not the writer's to
//! review: each file's original moves with it. A switch to another version
//! makes what it brought the original.
//!
//! A merge moves HEAD, and only the reading that finds HEAD moved applies it,
//! so a sync through Git and the watcher cannot both move one original.

use std::{collections::HashMap, path::Path};

use gpui::{App, Context};
use lattice_core::{git, overleaf::OverleafSyncResult};

use super::{Change, ReviewModes, Source, diff, editor_text, renames, try_store};

/// What Git did to the files being read since they were last looked at.
#[derive(Default)]
pub(super) struct Moved {
    /// HEAD moved under a reading of only some files: all are to be read.
    pub reread: bool,
    /// A switch: the files now as the version switched to has them.
    pub brought: Vec<String>,
    /// A switch: the files not in it.
    pub removed: Vec<String>,
    /// Merges and pulls, oldest first.
    pub merges: Vec<Merge>,
}

/// What one merge did to the files.
pub(super) struct Merge {
    renamed: Vec<(String, String)>,
    /// Each file it wrote, with its text before (`None`: it was not there).
    wrote: Vec<(String, Option<String>, String)>,
    removed: Vec<String>,
}

/// HEAD's newest entry, and what its moves since `seen` did to `paths`, each
/// with the text just read of it. A move may have written any file, so only a
/// reading of them `all` says what it did.
pub(super) fn read_moves(
    root: &Path,
    seen: Option<&str>,
    paths: &[(String, Option<&str>)],
    all: bool,
) -> (Option<String>, Moved) {
    let mut moved = Moved::default();
    let Some((newest, moves)) = git::head_moves(root, seen) else {
        return (None, moved);
    };
    let (Some(first), Some(last)) = (moves.first(), moves.last()) else {
        return (Some(newest), moved);
    };
    if !all {
        moved.reread = true;
        return (None, moved);
    }
    let names: Vec<String> = paths.iter().map(|(path, _)| path.clone()).collect();
    if moves.iter().any(|one| !one.merged) {
        let changed = git::paths_changed(root, &first.from, &last.to, false, &names);
        // Against what was read, not the disk as it is by now.
        moved.brought = (paths.iter())
            .filter(|(path, _)| changed.contains(path))
            .filter_map(|(path, text)| {
                let committed = git::committed_text(root, &last.to, path)?;
                (editor_text(&committed) == editor_text((*text)?)).then(|| path.clone())
            })
            .collect();
        moved.removed = git::paths_changed(root, &first.from, &last.to, true, &names);
        return (Some(newest), moved);
    }
    for one in &moves {
        let renamed = git::renamed_between(root, &one.from, &one.to);
        let old: HashMap<&String, &String> = renamed.iter().map(|(from, to)| (to, from)).collect();
        let mut names = names.clone();
        names.extend(renamed.iter().map(|(_, to)| to.clone()));
        names.sort();
        names.dedup();
        let wrote = git::paths_changed(root, &one.from, &one.to, false, &names)
            .into_iter()
            .filter_map(|path| {
                let after = git::committed_text(root, &one.to, &path)?;
                let was = old.get(&path).copied().unwrap_or(&path);
                let before = git::committed_text(root, &one.from, was);
                Some((path, before, after))
            })
            .collect();
        let mut removed = git::paths_changed(root, &one.from, &one.to, true, &names);
        removed.retain(|path| !renamed.iter().any(|(from, _)| from == path));
        moved.merges.push(Merge {
            renamed,
            wrote,
            removed,
        });
    }
    (Some(newest), moved)
}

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
        let (before, after) = (
            editor_text(before).into_owned(),
            editor_text(after).into_owned(),
        );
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

    pub(super) fn merged(&mut self, root: &Path, merge: &Merge, cx: &mut Context<Self>) {
        self.carried(root, &merge.renamed, cx);
        for (path, before, after) in &merge.wrote {
            match before {
                Some(before) => self.advance(root, path, before, after, cx),
                None => self.arrived(root, path, after, cx),
            }
        }
        for path in &merge.removed {
            self.departed(root, path, cx);
        }
    }

    /// A file a co-author made comes in as its own original.
    fn arrived(&mut self, root: &Path, path: &str, text: &str, cx: &mut Context<Self>) {
        if self.base_for(root, path).is_none() {
            self.set_base(root, path, editor_text(text).into_owned(), cx);
            self.reconcile(root, Some(vec![path.to_string()]), cx);
        }
    }

    fn departed(&mut self, root: &Path, path: &str, cx: &mut Context<Self>) {
        if !root.join(path).exists() {
            self.forget(root, path, cx);
        }
    }

    /// Co-authors' renames were made here, as (from, to): originals go along,
    /// even when the watcher has already read the old name as deleted and the
    /// new one as made.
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

/// The renames a sync did not name: it rewrites a file it has no edits of as
/// one deleted and one made, so the same text under one new name is the file.
fn unnamed_renames(result: &OverleafSyncResult) -> Vec<(String, String)> {
    let side = |gone: bool| -> Vec<renames::File> {
        (result.written.iter())
            .filter_map(|(path, texts)| {
                let text = match texts {
                    (Some(text), None) if gone => text,
                    (None, Some(text)) if !gone => text,
                    _ => return None,
                };
                Some(renames::File {
                    path: path.clone(),
                    text: editor_text(text).into_owned(),
                    identity: None,
                })
            })
            .collect()
    };
    renames::pair(&side(true), &side(false))
}

/// After an Overleaf sync: move each rename's original along, then the base of
/// every file it wrote itself. What it merged through Git it names none of:
/// the files are read again, and HEAD says what moved.
pub fn after_sync(root: &Path, result: &OverleafSyncResult, cx: &mut App) {
    let Some(store) = try_store(cx) else {
        return;
    };
    store.update(cx, |store, cx| {
        let mut renamed = result.renamed.clone();
        renamed.extend(unnamed_renames(result));
        store.carried(root, &renamed, cx);
        for (path, texts) in &result.written {
            match texts {
                (Some(before), Some(after)) => store.advance(root, path, before, after, cx),
                (None, Some(after)) if !renamed.iter().any(|(_, to)| to == path) => {
                    store.arrived(root, path, after, cx)
                }
                (_, None) => store.departed(root, path, cx),
                _ => {}
            }
        }
        if result.written.is_empty() && !result.pulled.is_empty() {
            store.reconcile(root, None, cx);
        }
        for (_, to) in &renamed {
            store.reconcile(root, Some(vec![to.clone()]), cx);
        }
    });
}
