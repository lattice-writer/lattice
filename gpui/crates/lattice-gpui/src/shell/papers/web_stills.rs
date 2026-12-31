//! After the papers are listed, the figures that stored webpages link to are
//! photographed, one page at a time, and set above their links.
//! lattice-core decides which pages may be changed; the window knows of the
//! edits not yet on disk.

use lattice_editor::write::{disk, permit, same_file};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

use gpui::{AppContext as _, Context};
use lattice_core::papers::{self as core_papers, StillPlan};

use super::Shell;
use crate::web_stills::{Page, capture};

#[derive(Default)]
pub(in crate::shell) struct Stills {
    running: bool,
    /// The papers were listed again while pages were being photographed.
    again: bool,
    /// Texts whose page could not be looked at, so an unreachable one is
    /// asked for once while the window is open. A page that was looked at is
    /// recorded in the project instead.
    unreached: HashSet<(PathBuf, String, String)>,
}

impl Shell {
    pub(in crate::shell) fn capture_web_stills(&mut self, cx: &mut Context<Self>) {
        if self.web_stills.running {
            self.web_stills.again = true;
            return;
        }
        self.web_stills.running = true;
        cx.spawn(async move |this, cx| {
            loop {
                let Ok(Some(root)) = this.update(cx, |this, cx| {
                    this.web_stills.again = false;
                    this.root(cx)
                }) else {
                    break;
                };
                let listed = root.clone();
                let ids = cx
                    .background_spawn(
                        async move { core_papers::web_papers_needing_stills(&listed) },
                    )
                    .await;
                for (id, text) in ids {
                    let key = (root.clone(), id.clone(), text);
                    let wanted = this.update(cx, |this, cx| {
                        this.root(cx).as_ref() == Some(&root)
                            && !this.web_stills.unreached.contains(&key)
                    });
                    match wanted {
                        Ok(true) => {}
                        Ok(false) => continue,
                        Err(_) => return,
                    }
                    let job_root = root.clone();
                    let plan = cx
                        .background_spawn(
                            async move { core_papers::plan_web_stills(&job_root, &id) },
                        )
                        .await;
                    let pictures = match plan {
                        Ok(Some(plan)) => capture(Page::Url(&plan.url), &plan.figures, cx)
                            .await
                            .map(|captured| (plan, captured.pictures)),
                        Ok(None) => continue,
                        Err(error) => Err(anyhow::anyhow!(error)),
                    };
                    let kept = this.update(cx, |this, cx| match pictures {
                        Ok((plan, pictures)) => {
                            if this.root(cx).as_ref() == Some(&root) {
                                this.apply_web_stills(&root, &plan, pictures, cx);
                            }
                        }
                        Err(error) => {
                            log::info!("could not photograph a webpage's figures: {error:#}");
                            this.web_stills.unreached.insert(key);
                        }
                    });
                    if kept.is_err() {
                        return;
                    }
                }
                let again = this.update(cx, |this, _| this.web_stills.again);
                if !matches!(again, Ok(true)) {
                    break;
                }
            }
            this.update(cx, |this, _| this.web_stills.running = false)
                .ok();
        })
        .detach();
    }

    fn apply_web_stills(
        &mut self,
        root: &Path,
        plan: &StillPlan,
        pictures: Vec<(usize, Vec<u8>)>,
        cx: &mut Context<Self>,
    ) {
        if pictures.is_empty() {
            core_papers::record_web_stills_tried(root, plan);
            return;
        }
        // Left unrecorded, so a later listing tries again.
        let page = root.join(plan.paper_path());
        if self.holds_edits(&page, cx) {
            return;
        }
        // Nobody asked for this write, so a refusal says nothing.
        let Ok(permit) = permit(root, move |file| same_file(file, &page), cx) else {
            return;
        };
        match disk::apply_web_stills(&permit, root, plan, pictures) {
            Ok(true) => self.reread_stored_pages(cx),
            Ok(false) => {}
            Err(error) => log::warn!("could not keep a webpage's figures: {error}"),
        }
    }
}
