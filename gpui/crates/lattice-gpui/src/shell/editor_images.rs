//! Looking after the images the editors save into the project
//! (lattice-core's `project/editor_images.rs`; `docs/markdown.md`).
//!
//! An image pasted or dropped into a Markdown file is recorded when it is
//! saved. Half a second after a buffer changes, a recorded image no text
//! file and no open buffer mentions moves out of the project tree into
//! `.research/held-images/`, and comes back the moment a buffer mentions it
//! again (⌘Z) or the visual editor asks for it (`md:load-asset`). When a
//! document or the project closes, the app quits or a project opens, what is
//! still unmentioned goes to the system Trash. A project linked to Overleaf
//! holds nothing and sweeps only once its sync is idle.

use std::{path::Path, time::Duration};

use gpui::{App, AppContext as _, Context, Entity};
use lattice_core::project::{
    self as core_project, EditorImageDestination, EditorImageOptions, EditorImagePass,
    EditorImageReport,
};

use super::Shell;
use crate::{editor_panel::EditorPanel, project::Project};

const HOLD_DELAY: Duration = Duration::from_millis(500);
/// An image saved this recently is left for its editor to insert.
const HOLD_GRACE_SECONDS: u64 = 1;
const SYNC_POLL: Duration = Duration::from_millis(250);
const SYNC_WAIT: Duration = Duration::from_secs(30);

/// The Markdown file an editor's saved images are recorded against. Other
/// files (a LaTeX source, the tree's own imports) record none, so their
/// images are never moved.
pub(super) fn recorded_document(editor: &EditorPanel) -> Option<String> {
    editor
        .relative()
        .to_ascii_lowercase()
        .ends_with(".md")
        .then(|| editor.relative().to_string())
}

fn tidy(root: &Path, pass: EditorImagePass, buffers: &[String]) -> Option<EditorImageReport> {
    tidy_under(root, pass, buffers, None)
}

fn tidy_under(
    root: &Path,
    pass: EditorImagePass,
    buffers: &[String],
    only_documents_under: Option<&str>,
) -> Option<EditorImageReport> {
    let options = EditorImageOptions {
        buffers,
        destination: EditorImageDestination::Trash,
        grace_seconds: if pass == EditorImagePass::Hold {
            HOLD_GRACE_SECONDS
        } else {
            0
        },
        only_documents_under,
    };
    core_project::tidy(root, pass, &options)
        .inspect_err(|error| log::warn!("editor images: {error}"))
        .ok()
}

impl Shell {
    /// The text of every open buffer, saved or not: a mention in any of them
    /// keeps its image.
    fn image_buffers(&mut self, cx: &App) -> Vec<String> {
        self.open_editors()
            .iter()
            .map(|editor| editor.read(cx).text_and_caret(cx).0)
            .collect()
    }

    /// A buffer changed or was saved: hold and put back images once it has
    /// rested for a moment.
    pub(super) fn schedule_image_hold(&mut self, cx: &mut Context<Self>) {
        if self.project.is_none() {
            return;
        }
        self._image_hold = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(HOLD_DELAY).await;
            this.update(cx, |this, cx| {
                let Some(project) = this.project.clone() else {
                    return;
                };
                let buffers = this.image_buffers(cx);
                Self::run_image_pass(project, EditorImagePass::Hold, buffers, cx);
            })
            .ok();
        }));
    }

    /// A document closed or a project opened: send what nothing mentions to
    /// the Trash. In a project linked to Overleaf it waits for the sync to be
    /// idle first.
    pub(super) fn settle_images(&mut self, cx: &mut Context<Self>) {
        let Some(project) = self.project.clone() else {
            return;
        };
        let linked = self.overleaf.read(cx).linked();
        cx.spawn(async move |this, cx| {
            let mut waited = Duration::ZERO;
            while linked
                && waited < SYNC_WAIT
                && this
                    .read_with(cx, |this, cx| this.overleaf.read(cx).syncing())
                    .unwrap_or(false)
            {
                cx.background_executor().timer(SYNC_POLL).await;
                waited += SYNC_POLL;
            }
            this.update(cx, |this, cx| {
                // The project may have been left meanwhile: its buffers went
                // with its editors, saved.
                let buffers = if this.project.as_ref() == Some(&project) {
                    this.image_buffers(cx)
                } else {
                    Vec::new()
                };
                Self::run_image_pass(project, EditorImagePass::Settle, buffers, cx);
            })
            .ok();
        })
        .detach();
    }

    /// Documents or folders were deleted from the tree: the images their
    /// Markdown saved go to the Trash unless something else mentions them.
    /// A project linked to Overleaf waits for the sweep at close, once its
    /// sync is idle.
    pub(super) fn settle_images_of(&mut self, deleted: &[String], cx: &mut Context<Self>) {
        let Some(project) = self.project.clone() else {
            return;
        };
        if self.overleaf.read(cx).linked() {
            return;
        }
        let root = project.read(cx).root().to_path_buf();
        let buffers = self.image_buffers(cx);
        let deleted = deleted.to_vec();
        cx.spawn(async move |this, cx| {
            let changed = cx
                .background_spawn(async move {
                    deleted.iter().fold(false, |changed, path| {
                        let report =
                            tidy_under(&root, EditorImagePass::Settle, &buffers, Some(path));
                        changed || report.is_some_and(|report| report.changed_the_tree())
                    })
                })
                .await;
            if changed {
                this.update(cx, |_, cx| {
                    project.update(cx, |project, cx| project.entries_changed(cx))
                })
                .ok();
            }
        })
        .detach();
    }

    /// The window is leaving `project` for another: settle it as it stands.
    pub(super) fn settle_images_leaving(
        &mut self,
        project: Entity<Project>,
        cx: &mut Context<Self>,
    ) {
        let buffers = self.image_buffers(cx);
        Self::run_image_pass(project, EditorImagePass::Settle, buffers, cx);
    }

    /// The app is quitting: no time to wait for a task, and the editors have
    /// just written what they hold. A sync still running leaves it for the
    /// next time the project opens.
    pub(super) fn settle_images_at_quit(&mut self, cx: &mut Context<Self>) {
        let Some(project) = self.project.clone() else {
            return;
        };
        let bridge = self.overleaf.read(cx);
        if bridge.linked() && bridge.syncing() {
            return;
        }
        let root = project.read(cx).root().to_path_buf();
        let buffers = self.image_buffers(cx);
        tidy(&root, EditorImagePass::Settle, &buffers);
    }

    fn run_image_pass(
        project: Entity<Project>,
        pass: EditorImagePass,
        buffers: Vec<String>,
        cx: &mut Context<Self>,
    ) {
        let root = project.read(cx).root().to_path_buf();
        cx.spawn(async move |this, cx| {
            let report = cx
                .background_spawn(async move { tidy(&root, pass, &buffers) })
                .await;
            if report.is_some_and(|report| report.changed_the_tree()) {
                this.update(cx, |_, cx| {
                    project.update(cx, |project, cx| project.entries_changed(cx))
                })
                .ok();
            }
        })
        .detach();
    }
}
