//! Doubled formulas of stored papers written once: after a project opens for
//! every paper holding nothing of the writer's, and for one asked for from its
//! row. lattice-core decides which and what changes; the window knows of the
//! edits not yet on disk and holds the annotations.

use std::time::{Duration, Instant};

use crate::leave::permit_or_say;
use lattice_editor::write::{disk, permit, within};

use gpui::{AppContext as _, Context};
use lattice_core::papers::{self as core_papers, FormulaAnchor, PaperSummary};
use lattice_i18n::t;

use super::Shell;
use crate::annotations::store;
use crate::notices;

/// How long Fix formulas waits for the project's annotations to be read.
const READ_PATIENCE: Duration = Duration::from_secs(5);

impl Shell {
    pub(in crate::shell) fn repair_formulas(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.root(cx) else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let listed = root.clone();
            let ids = cx
                .background_spawn(
                    async move { core_papers::papers_awaiting_formula_repair(&listed) },
                )
                .await;
            for id in ids {
                // Writes on this thread, so no edit can begin between the look
                // at the editors and the write; one paper a turn.
                let open = this.update(cx, |this, cx| {
                    if this.root(cx).as_ref() != Some(&root) {
                        return false;
                    }
                    let folder = root.join(".research/papers").join(&id);
                    if this.holds_edits(&folder.join("paper.md"), cx) {
                        return true;
                    }
                    // Nobody asked for this write, so a refusal says nothing.
                    let Ok(permit) = permit(&root, move |file| within(file, &folder), cx) else {
                        return true;
                    };
                    match disk::repair_formulas_unasked(&permit, &root, &id) {
                        Ok(true) => this.reread_stored_pages(cx),
                        Ok(false) => {}
                        Err(error) => log::warn!("could not repair a paper's formulas: {error}"),
                    }
                    true
                });
                if !matches!(open, Ok(true)) {
                    return;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(1))
                    .await;
            }
        })
        .detach();
    }

    /// Saved first, so an edit still in a buffer goes into the copy kept; the
    /// annotations are read first, so none is left behind.
    pub(super) fn fix_formulas(&mut self, paper: PaperSummary, cx: &mut Context<Self>) {
        let Some(root) = self.root(cx) else {
            return;
        };
        let folder = root.join(".research/papers").join(&paper.arxiv_id);
        if permit_or_say(&root, move |file| within(file, &folder), cx).is_none() {
            return;
        }
        let saves = Self::save_dirty(&self.open_editors(), cx);
        let annotations = store::store(cx);
        annotations.update(cx, |store, cx| store.ensure(&root, cx));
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
            let started = Instant::now();
            while !cx.update(|cx| annotations.read(cx).loaded(&root)) {
                if started.elapsed() > READ_PATIENCE {
                    cx.update(|cx| {
                        notices::error(
                            t!("Annotations"),
                            t!("This project's annotations are still being read. Try again in a moment."),
                            cx,
                        )
                    });
                    return;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(50))
                    .await;
            }
            this.update(cx, |this, cx| {
                if this.root(cx).as_ref() != Some(&root) {
                    return;
                }
                let folder = root.join(".research/papers").join(&paper.arxiv_id);
                let Some(permit) = permit_or_say(&root, move |file| within(file, &folder), cx)
                else {
                    return;
                };
                let comments = annotations
                    .read(cx)
                    .notes(&root)
                    .map(|notes| notes.annotations.clone())
                    .unwrap_or_default();
                match disk::fix_formulas(&permit, &root, &paper.arxiv_id, &comments) {
                    Ok(moved) => {
                        annotations.update(cx, |store, cx| {
                            store.commit(&root, |notes| move_anchors(&mut notes.annotations, &moved), cx)
                        });
                        this.reread_stored_pages(cx);
                    }
                    Err(error) => notices::error(t!("Papers"), error, cx),
                }
            })
            .ok();
        })
        .detach();
    }
}

/// The notes themselves did not change, so neither does their `updated_at`.
fn move_anchors(
    comments: &mut [lattice_core::project::EditorComment],
    moved: &[FormulaAnchor],
) -> bool {
    let mut changed = false;
    for next in moved {
        if let Some(comment) = comments.iter_mut().find(|comment| comment.id == next.id) {
            comment.from = next.from;
            comment.to = next.to;
            comment.quote.clone_from(&next.quote);
            comment.prefix.clone_from(&next.prefix);
            comment.suffix.clone_from(&next.suffix);
            changed = true;
        }
    }
    changed
}
