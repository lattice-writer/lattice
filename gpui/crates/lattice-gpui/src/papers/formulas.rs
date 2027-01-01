//! Fix formulas, a stored paper's row menu, offered while its text still
//! holds formulas an earlier converter wrote twice.

use std::{collections::HashSet, path::Path};

use gpui::{AppContext as _, Context, WeakEntity};
use gpui_kit::component::menu::PopupMenuItem;
use lattice_core::papers::{self as core_papers, PaperSummary};
use lattice_i18n::t;
use lattice_ui::Icon;

use super::{PapersEvent, PapersPanel};

impl PapersPanel {
    /// Which papers the row menu offers the fix on, read off the window
    /// thread: each one's text is gone through.
    pub(super) fn find_fixable_formulas(&mut self, generation: u64, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else {
            return;
        };
        let papers = self.papers.clone();
        let scan = cx.background_spawn(async move { fixable(&root, &papers) });
        self._formulas = Some(cx.spawn(async move |this, cx| {
            let fixable = scan.await;
            this.update(cx, |this, cx| {
                if this.load_generation == generation {
                    this.fixable_formulas = fixable;
                    cx.notify();
                }
            })
            .ok();
        }));
    }
}

fn fixable(root: &Path, papers: &[PaperSummary]) -> HashSet<String> {
    papers
        .iter()
        .filter(|paper| paper.has_full_text)
        .filter(|paper| core_papers::can_fix_formulas(root, &paper.arxiv_id))
        .map(|paper| paper.arxiv_id.clone())
        .collect()
}

pub(super) fn menu_item(view: WeakEntity<PapersPanel>, paper: PaperSummary) -> PopupMenuItem {
    PopupMenuItem::new(t!("Fix formulas"))
        .icon(Icon::REFRESH.kit())
        .on_click(move |_, _, cx| {
            view.update(cx, |_, cx| {
                cx.emit(PapersEvent::FixFormulas(Box::new(paper.clone())))
            })
            .ok();
        })
}
