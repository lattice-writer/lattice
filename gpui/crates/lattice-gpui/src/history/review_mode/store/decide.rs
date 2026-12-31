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
            self.stamp(root, path);
            self.bump(root, path);
            let Some(review) = self.projects.get_mut(root).filter(|review| review.active) else {
                return;
            };
            review.authors.remove(path);
            review.bases.insert(path.clone(), text.clone());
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
                    if unchanged || this.holds(&root, path) == after {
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
}
