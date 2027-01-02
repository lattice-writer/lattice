//! Doubled formulas of stored papers written once, after a project opens, for
//! every paper holding nothing of the writer's. lattice-core decides which and
//! what changes, off this thread, and writes on it; the window knows of the
//! edits and annotations not yet on disk.

use std::path::Path;

use lattice_editor::write::{disk, permit, within};

use gpui::{AppContext as _, Context};
use lattice_core::papers::{self as core_papers, FormulaRepair};

use super::Shell;
use crate::annotations::store;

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
            Ok(true) => self.reread_stored_pages(cx),
            Ok(false) => {}
            Err(error) => log::warn!("could not repair a paper's formulas: {error}"),
        }
    }
}
