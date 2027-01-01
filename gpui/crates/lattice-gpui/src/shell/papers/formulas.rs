//! Doubled formulas of stored papers written once: after a project opens for
//! every paper holding nothing of the writer's, and for one asked for from its
//! row. lattice-core decides which and what changes, off this thread, and
//! writes on it; the window knows of the edits and annotations not yet on
//! disk.

use std::{
    path::Path,
    time::{Duration, Instant},
};

use crate::leave::permit_or_say;
use lattice_editor::write::{disk, permit, within};

use gpui::{AppContext as _, Context};
use lattice_core::{
    papers::{self as core_papers, FormulaAnchor, FormulaRepair, PaperSummary},
    project::EditorComment,
};
use lattice_i18n::t;

use super::Shell;
use crate::annotations::store;
use crate::notices;

/// How long Fix formulas waits for the project's annotations to be read and saved.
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
                let (job_root, job) = (root.clone(), id.clone());
                let prepared = cx
                    .background_spawn(async move {
                        core_papers::prepare_formula_repair(&job_root, &job)
                    })
                    .await;
                let open = this.update(cx, |this, cx| {
                    if this.root(cx).as_ref() != Some(&root) {
                        return false;
                    }
                    match prepared {
                        Ok(Some(repair)) => this.apply_formula_repair(&root, &id, &repair, cx),
                        Ok(None) => {}
                        Err(error) => log::warn!("could not repair a paper's formulas: {error}"),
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
    /// editors and the annotations, and the write.
    fn apply_formula_repair(
        &mut self,
        root: &Path,
        id: &str,
        repair: &FormulaRepair,
        cx: &mut Context<Self>,
    ) {
        let folder = root.join(".research/papers").join(id);
        let text = format!(".research/papers/{id}/paper.md");
        // A note not yet saved is the writer's too.
        let annotated = store::store(cx).read(cx).notes(root).is_some_and(|notes| {
            notes.annotations.iter().any(|note| {
                note.path
                    .trim_start_matches("./")
                    .eq_ignore_ascii_case(&text)
            })
        });
        if annotated || self.holds_edits(&root.join(text), cx) {
            return;
        }
        // Nobody asked for this write, so a refusal says nothing.
        let Ok(permit) = permit(root, move |file| within(file, &folder), cx) else {
            return;
        };
        match disk::commit_formula_repair(&permit, root, repair) {
            Ok(Some(_)) => self.reread_stored_pages(cx),
            Ok(None) => {}
            Err(error) => log::warn!("could not repair a paper's formulas: {error}"),
        }
    }

    /// Saved first, so an edit still in a buffer goes into the copy kept; the
    /// annotations are read and saved first, so none is left behind.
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
            // Read again where a note was made while the paper was read: the
            // repair moves the notes the file holds.
            let prepared = loop {
                let (ready, failure) = cx.update(|cx| {
                    let store = annotations.read(cx);
                    (
                        store.loaded(&root) && store.saved(&root),
                        store
                            .read_failure(&root)
                            .or_else(|| store.save_failure(&root))
                            .map(str::to_string),
                    )
                });
                if let Some(error) = failure {
                    cx.update(|cx| notices::error(t!("Annotations"), error, cx));
                    return;
                }
                if ready {
                    let (job_root, id) = (root.clone(), paper.arxiv_id.clone());
                    let prepared = cx
                        .background_spawn(async move {
                            core_papers::prepare_formula_fix(&job_root, &id)
                        })
                        .await;
                    if cx.update(|cx| annotations.read(cx).saved(&root)) {
                        break prepared;
                    }
                }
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
            };
            this.update(cx, |this, cx| {
                if this.root(cx).as_ref() != Some(&root) {
                    return;
                }
                let repair = match prepared {
                    Ok(Some(repair)) => repair,
                    Ok(None) => return,
                    Err(error) => return notices::error(t!("Papers"), error, cx),
                };
                let folder = root.join(".research/papers").join(&paper.arxiv_id);
                // Typed since the save: the row still offers the fix.
                if this.holds_edits(&folder.join("paper.md"), cx) {
                    return;
                }
                let Some(permit) = permit_or_say(&root, move |file| within(file, &folder), cx)
                else {
                    return;
                };
                match disk::commit_formula_repair(&permit, &root, &repair) {
                    Ok(Some(moved)) => {
                        // Already moved on disk; the notes held here follow.
                        annotations.update(cx, |store, cx| {
                            store.commit(&root, |notes| move_anchors(&mut notes.annotations, &moved), cx)
                        });
                        this.reread_stored_pages(cx);
                    }
                    Ok(None) => {}
                    Err(error) => notices::error(t!("Papers"), error, cx),
                }
            })
            .ok();
        })
        .detach();
    }
}

/// The notes themselves did not change, so neither does their `updated_at`.
fn move_anchors(comments: &mut [EditorComment], moved: &[FormulaAnchor]) -> bool {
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
