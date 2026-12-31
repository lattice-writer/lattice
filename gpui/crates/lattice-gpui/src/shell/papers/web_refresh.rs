//! Stored web pages converted anew: one asked for from its row, and after a
//! project opens every one whose text holds nothing of the writer's, one at a
//! time. lattice-core decides which those are; the window knows of the edits
//! not yet on disk.

use crate::leave::permit_or_say;
use lattice_editor::write::{disk, permit, same_file, within};
use std::{path::Path, sync::atomic::AtomicBool};

use gpui::{AppContext as _, Context};
use lattice_core::papers::{self as core_papers, PaperSummary, WebUpdate};
use lattice_i18n::t;

use super::Shell;
use crate::notices;

impl Shell {
    /// Saved first, so an edit still in a buffer goes into the copy kept.
    pub(super) fn refetch_web_page(&mut self, paper: PaperSummary, cx: &mut Context<Self>) {
        let Some(root) = self.root(cx) else {
            return;
        };
        let folder = root.join(".research/papers").join(&paper.arxiv_id);
        // Asked here so nothing is saved for a refresh that has to wait; the
        // download asks again.
        if permit_or_say(&root, move |file| within(file, &folder), cx).is_none() {
            return;
        }
        let saves = Self::save_dirty(&self.open_editors(), cx);
        cx.spawn(async move |this, cx| {
            for save in saves {
                match save.await {
                    Ok(true) => {}
                    Ok(false) => return,
                    Err(error) => {
                        cx.update(|cx| notices::error(t!("Papers"), format!("{error:#}"), cx));
                        return;
                    }
                }
            }
            this.update(cx, |this, cx| {
                if this.root(cx) == Some(root) {
                    this.papers
                        .update(cx, |papers, cx| papers.refetch_saved(paper, cx));
                }
            })
            .ok();
        })
        .detach();
    }

    pub(in crate::shell) fn update_web_pages(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.root(cx) else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let listed = root.clone();
            let ids = cx
                .background_spawn(async move { core_papers::web_papers_to_update(&listed) })
                .await;
            for id in ids {
                let job_root = root.clone();
                let update = cx
                    .background_spawn(async move {
                        core_papers::prepare_web_update(&job_root, &id, &AtomicBool::new(false))
                    })
                    .await;
                let open = this.update(cx, |this, cx| {
                    if this.root(cx).as_ref() != Some(&root) {
                        return false;
                    }
                    match update {
                        Ok(Some(update)) => this.apply_web_update(&root, update, cx),
                        Ok(None) => {}
                        Err(error) => log::warn!("could not update a stored webpage: {error}"),
                    }
                    true
                });
                if !matches!(open, Ok(true)) {
                    return;
                }
            }
        })
        .detach();
    }

    /// Writes on this thread, so no edit can begin between the look at the
    /// editors and the write.
    fn apply_web_update(&mut self, root: &Path, update: WebUpdate, cx: &mut Context<Self>) {
        let page = root.join(update.paper_path());
        if self.holds_edits(&page, cx) {
            return;
        }
        // Nobody asked for this write, so a refusal says nothing.
        let Ok(permit) = permit(root, move |file| same_file(file, &page), cx) else {
            return;
        };
        match disk::apply_web_update(&permit, update, root) {
            Ok(true) => self.reread_stored_pages(cx),
            Ok(false) => {}
            Err(error) => log::warn!("could not update a stored webpage: {error}"),
        }
    }

    /// Whether writing `path` would lose edits an editor holds unsaved.
    pub(super) fn holds_edits(&mut self, path: &Path, cx: &mut Context<Self>) -> bool {
        self.open_editors().iter().any(|editor| {
            let editor = editor.read(cx);
            editor.path() == path && editor.is_dirty(cx)
        })
    }

    /// Shows a stored page's new text.
    pub(super) fn reread_stored_pages(&mut self, cx: &mut Context<Self>) {
        for editor in self.open_editors() {
            editor.update(cx, |editor, cx| editor.check_disk(cx));
        }
        self.papers.update(cx, |papers, cx| papers.reload(cx));
    }
}
