//! Deciding on whole files, and taking a decision back. An open file that is
//! being edited is decided in its editor (`editor_panel/review_marks/decide.rs`);
//! the rest is written here, and only while each file still holds what was
//! reviewed. What was reviewed is what tracking last saw: deciding reads no
//! file again.

use lattice_editor::write::disk;
use std::path::Path;

use gpui::{Context, Task};
use lattice_core::project::Authorship;

use super::{Change, ReviewModes, Source, decisions_permit, editor_text, report};
use crate::editor_panel::EditorPanelEvent;

/// How many decisions on one file are remembered for their undo.
const REMEMBERED: usize = 32;

/// A file going from what it was reviewed as to what was decided.
#[derive(Clone, Debug)]
pub struct Decision {
    pub path: String,
    /// What was reviewed; none when the file was not there.
    pub before: Option<String>,
    /// What it becomes; none for no file.
    pub after: Option<String>,
    /// Who had written into it, put back with an undo.
    pub authors: Option<Authorship>,
    /// This takes an earlier decision back.
    pub undoes: bool,
}

impl Decision {
    pub fn reversed(&self) -> Self {
        Self {
            path: self.path.clone(),
            before: self.after.clone(),
            after: self.before.clone(),
            authors: self.authors.clone(),
            undoes: !self.undoes,
        }
    }
}

impl ReviewModes {
    /// Accept all that waits in `paths`: the files stay as they are.
    pub fn accept(&mut self, root: &Path, paths: &[String], cx: &mut Context<Self>) {
        for path in paths {
            if self.blocked(root, path).is_some() {
                continue;
            }
            if self.change(root, path) == Some(Change::Deleted) {
                self.forget(root, path, cx);
                continue;
            }
            let Some(text) = self
                .authorship(root, path)
                .map(|authorship| authorship.seen.clone())
            else {
                continue;
            };
            let was_agent = self.agent_pending_paths(root).contains(path.as_str());
            let changed = self
                .base_arc(root, path)
                .is_none_or(|base| !super::same_content(path, &base, &text));
            if changed {
                self.note_local_accept(root, path, was_agent);
            }
            self.stamp(root, path);
            self.bump(root, path);
            let Some(review) = self.projects.get_mut(root).filter(|review| review.active) else {
                return;
            };
            review.authors.remove(path);
            review
                .bases
                .insert(path.clone(), std::sync::Arc::from(text.as_str()));
            self.save_soon(root, path, true, cx);
            self.refresh(root, path, Some(&text), cx);
        }
    }

    /// What rejecting `paths` would do: each back to its base, a new one gone.
    pub fn rejections(&self, root: &Path, paths: &[String]) -> Vec<Decision> {
        paths
            .iter()
            .filter_map(|path| {
                let change = self.change(root, path)?;
                let before = self.holds(root, path);
                if self.blocked(root, path).is_some()
                    || before.is_none() && change != Change::Deleted
                {
                    return None;
                }
                // Only a new file may be taken away: any other with no
                // original at hand is left as it is.
                let after = self.base_for(root, path);
                if after.is_none() && change != Change::New {
                    return None;
                }
                Some(Decision {
                    path: path.clone(),
                    before,
                    after,
                    authors: self.authorship(root, path).cloned(),
                    undoes: false,
                })
            })
            .collect()
    }

    /// The text of `path` is going from `before` to `after` by a decision.
    pub fn decided(&mut self, root: &Path, path: &str, before: &str, after: &str) {
        if let Some(review) = self.projects.get_mut(root) {
            let decided = review.decided.entry(path.to_string()).or_default();
            if decided.len() == REMEMBERED {
                decided.remove(0);
            }
            decided.push((before.to_string(), after.to_string()));
        }
    }

    /// Write `decisions` to disk: an edited or deleted file gets its text, a
    /// new one goes to the Trash. A file written since it was reviewed is left
    /// alone. Settles with the ones made.
    pub fn write(
        &mut self,
        root: &Path,
        decisions: Vec<Decision>,
        cx: &mut Context<Self>,
    ) -> Task<Vec<Decision>> {
        // A write made after this one was asked for is newer than it.
        let versions: Vec<(String, u64)> = decisions
            .iter()
            .map(|decision| (decision.path.clone(), self.version(root, &decision.path)))
            .collect();
        let Some(permit) = decisions_permit(root, &decisions, cx) else {
            return Task::ready(Vec::new());
        };
        for decision in &decisions {
            if let (Some(before), Some(after)) = (&decision.before, &decision.after) {
                self.decided(root, &decision.path, before, after);
            }
        }
        let write_root = root.to_path_buf();
        let written = self.queued(
            root,
            move || {
                let mut done = Vec::new();
                let mut failed = Vec::new();
                for decision in decisions {
                    match disk::replace_tracked(
                        &permit,
                        &write_root,
                        &decision.path,
                        decision.before.as_deref(),
                        decision.after.as_deref(),
                    ) {
                        Ok(()) => done.push(decision),
                        Err(message) => failed.push((decision.path, message)),
                    }
                }
                (done, failed)
            },
            cx,
        );
        let root = root.to_path_buf();
        cx.spawn(async move |this, cx| {
            let (done, failed) = written.await;
            this.update(cx, |this, cx| {
                if !failed.is_empty() {
                    for (_, message) in &failed {
                        report(message, cx);
                    }
                    let paths = failed.into_iter().map(|(path, _)| path).collect();
                    this.reconcile(&root, Some(paths), cx);
                }
                for decision in &done {
                    let path = &decision.path;
                    let unchanged = versions
                        .iter()
                        .any(|(at, version)| at == path && *version == this.version(&root, path));
                    let after = decision.after.as_deref().map(editor_text);
                    if unchanged || this.holds(&root, path).as_deref() == after.as_deref() {
                        this.wrote(&root, decision, cx);
                    } else {
                        this.reconcile(&root, Some(vec![path.clone()]), cx);
                    }
                    if decision.after.is_none() {
                        this.close_trashed(&root, path, cx);
                    }
                }
                let paths: Vec<String> =
                    done.iter().map(|decision| decision.path.clone()).collect();
                crate::agent::host_writes::note(&root, paths, cx);
            })
            .ok();
            done
        })
    }

    /// Tell `path`'s editors the file went by the writer's own decision, or
    /// they report it deleted outside Lattice. One with unsaved edits is left
    /// to offer them back.
    fn close_trashed(&self, root: &Path, path: &str, cx: &mut Context<Self>) {
        for (open, editor) in self.editors_in(root, None, cx) {
            if open == path && !editor.read(cx).is_dirty(cx) {
                editor.update(cx, |editor, cx| {
                    editor.file_deleted();
                    cx.emit(EditorPanelEvent::Close);
                });
            }
        }
    }

    fn wrote(&mut self, root: &Path, decision: &Decision, cx: &mut Context<Self>) {
        let path = &decision.path;
        match &decision.after {
            Some(text) => {
                self.observe(root, path, text, Source::Decision, cx);
                if decision.undoes {
                    self.set_authorship(root, path, decision.authors.clone(), cx);
                    self.refresh(root, path, Some(&editor_text(text)), cx);
                }
            }
            // Trashed: a restored deletion is one again, a new file leaves
            // nothing behind.
            None if self.base_for(root, path).is_some() => {
                self.set_authorship(root, path, decision.authors.clone(), cx);
                self.bump(root, path);
                if let Some(review) = self.projects.get_mut(root) {
                    review.changes.insert(path.clone(), Change::Deleted);
                }
                cx.notify();
            }
            None => self.forget(root, path, cx),
        }
    }

    /// Paths in `root` that currently have waiting changes touched by `Author::Agent`.
    pub fn agent_pending_paths(&self, root: &Path) -> std::collections::BTreeSet<String> {
        let Some(review) = self.on(root) else {
            return std::collections::BTreeSet::new();
        };
        review
            .changes
            .keys()
            .filter(|path| {
                review.authors.get(*path).is_some_and(|authorship| {
                    authorship
                        .everyone()
                        .contains(&lattice_core::project::Author::Agent)
                })
            })
            .cloned()
            .collect()
    }

    /// Return `true` when `path` has a waiting hunk at byte range `from..to`
    /// authored by `Author::Agent`.
    pub fn is_agent_hunk(&self, root: &Path, path: &str, from: usize, to: usize) -> bool {
        self.authors(root, path, from, to)
            .contains(&lattice_core::project::Author::Agent)
    }

    /// Snapshot local waiting hunks in `path` as `LocalHunkInput`s, alongside `(base, text)`.
    pub fn local_hunk_inputs(
        &self,
        root: &Path,
        path: &str,
        current: &str,
    ) -> Option<(String, Vec<lattice_core::overleaf::LocalHunkInput>)> {
        let base = self.base_arc(root, path)?;
        let hunks = super::diff::hunks(&base, current);
        let inputs = hunks
            .into_iter()
            .map(|hunk| lattice_core::overleaf::LocalHunkInput {
                base_from: hunk.base_from,
                base_to: hunk.base_to,
                from: hunk.from,
                to: hunk.to,
                removed: hunk.removed(&base).to_string(),
                added: hunk.added(current).to_string(),
            })
            .collect();
        Some((base.to_string(), inputs))
    }

    /// Advance `path`'s local base for the exact promoted hunks (never using
    /// subset indices against the full file's hunk list).
    pub fn accept_promoted_hunks(
        &mut self,
        root: &Path,
        path: &str,
        promoted: &[lattice_core::overleaf::LocalHunkInput],
        replacements: &[(usize, String)],
        cx: &mut Context<Self>,
    ) {
        if promoted.is_empty() {
            return;
        }
        let Some(base) = self.base_arc(root, path) else {
            return;
        };
        let rep_map: std::collections::HashMap<usize, &str> =
            replacements.iter().map(|(i, s)| (*i, s.as_str())).collect();
        let mut edits: Vec<(usize, usize, usize, &str)> = promoted
            .iter()
            .enumerate()
            .filter_map(|(idx, hunk)| {
                if hunk.base_from > hunk.base_to
                    || hunk.base_to > base.len()
                    || !base.is_char_boundary(hunk.base_from)
                    || !base.is_char_boundary(hunk.base_to)
                {
                    return None;
                }
                if &base[hunk.base_from..hunk.base_to] != hunk.removed.as_str() {
                    return None;
                }
                let replacement = rep_map.get(&idx).copied().unwrap_or(hunk.added.as_str());
                Some((hunk.base_from, hunk.base_to, idx, replacement))
            })
            .collect();
        if edits.is_empty() {
            return;
        }
        edits.sort_by_key(|(from, to, idx, _)| std::cmp::Reverse((*from, *to, *idx)));
        let mut next_base = base.to_string();
        for (from, to, _, replacement) in edits {
            next_base.replace_range(from..to, replacement);
        }
        self.set_base(root, path, next_base, cx);
    }
}
