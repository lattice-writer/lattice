//! Accepting and rejecting whole files no editor holds, and taking a
//! rejection back. An open file is its editor's, where each is an undo step.

use std::path::{Path, PathBuf};

use gpui::{Context, Task};
use lattice_core::project;

use super::{Change, ReviewModes, Source, report};

/// A file as it was before a rejection: its text, or none when it was not
/// there.
pub type Kept = Vec<(String, Option<String>)>;

impl ReviewModes {
    /// Accept all that waits in `paths`: the files stay as they are.
    pub fn accept(&mut self, root: &Path, paths: &[String], cx: &mut Context<Self>) {
        for path in paths {
            if self.change(root, path) == Some(Change::Deleted) {
                self.forget(root, path, cx);
                continue;
            }
            let seen = self
                .on(root)
                .and_then(|review| review.authors.get(path))
                .map(|authorship| authorship.seen.clone());
            let Some(text) = seen.or_else(|| project::tracked_text(root, path)) else {
                continue;
            };
            if let Some(review) = self.projects.get_mut(root) {
                review.authors.remove(path);
            }
            self.set_base(root, path, super::editor_text(&text), cx);
        }
    }

    /// Put `paths` back to their bases on disk: an edited or deleted file is
    /// written, a new one goes to the Trash. Settles with what they held.
    pub fn reject(&mut self, root: &Path, paths: &[String], cx: &mut Context<Self>) -> Task<Kept> {
        let wanted: Vec<(String, Option<String>)> = paths
            .iter()
            .filter(|path| self.change(root, path).is_some())
            .map(|path| (path.clone(), self.base_for(root, path)))
            .collect();
        self.put(root.to_path_buf(), wanted, cx)
    }

    /// Take a rejection back: the files hold again what they held.
    pub fn restore(&mut self, root: &Path, kept: Kept, cx: &mut Context<Self>) {
        self.put(root.to_path_buf(), kept, cx).detach();
    }

    /// Write each file's text, or trash it where there is none, and record
    /// it as the writer's doing.
    fn put(&mut self, root: PathBuf, files: Kept, cx: &mut Context<Self>) -> Task<Kept> {
        let write_root = root.clone();
        let written = cx.background_executor().spawn(async move {
            let mut before = Kept::new();
            let mut done: Kept = Vec::new();
            let mut failed = None;
            for (path, text) in files {
                let was = project::tracked_text(&write_root, &path);
                let result = match &text {
                    Some(text) => project::apply_editor_transaction(
                        &write_root,
                        path.clone(),
                        text.clone(),
                        None,
                        None,
                    )
                    .map(|_| ()),
                    None if was.is_some() => project::trash_tracked_file(&write_root, &path),
                    None => Ok(()),
                };
                match result {
                    Ok(()) => {
                        before.push((path.clone(), was));
                        done.push((path, text));
                    }
                    Err(message) => failed = Some(message),
                }
            }
            (before, done, failed)
        });
        cx.spawn(async move |this, cx| {
            let (before, done, failed) = written.await;
            this.update(cx, |this, cx| {
                if let Some(message) = failed {
                    report(&message, cx);
                }
                let paths: Vec<String> = done.iter().map(|(path, _)| path.clone()).collect();
                for (path, text) in done {
                    match text {
                        Some(text) => this.observe(&root, &path, &text, Source::Typed, cx),
                        // Trashed: a new file leaves nothing behind, a
                        // restored deletion is one again.
                        None if this.base_for(&root, &path).is_some() => {
                            if let Some(review) = this.projects.get_mut(&root) {
                                review.changes.insert(path, Change::Deleted);
                            }
                            cx.notify();
                        }
                        None => this.forget(&root, &path, cx),
                    }
                }
                crate::agent::host_writes::note(&root, paths, cx);
            })
            .ok();
            before
        })
    }
}
