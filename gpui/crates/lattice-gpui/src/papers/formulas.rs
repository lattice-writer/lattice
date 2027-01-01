//! Fix formulas, a stored paper's row menu, offered while its text still
//! holds formulas an earlier converter wrote twice.

use std::{collections::HashMap, fs, path::Path, time::SystemTime};

use gpui::{AppContext as _, Context, WeakEntity};
use gpui_kit::component::menu::PopupMenuItem;
use lattice_core::papers::{self as core_papers, PaperSummary};
use lattice_i18n::t;
use lattice_ui::Icon;

use super::{PapersEvent, PapersPanel};

/// For each paper, the text last gone through (when written and how long) and
/// whether it held a formula to fix.
pub(super) type Fixable = HashMap<String, (Option<(SystemTime, u64)>, bool)>;

impl PapersPanel {
    /// Which papers the row menu offers the fix on, read off the window
    /// thread; only a text that changed is gone through again.
    pub(super) fn find_fixable_formulas(&mut self, generation: u64, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else {
            return;
        };
        let papers = self.papers.clone();
        let known = self.fixable_formulas.clone();
        let scanned = root.clone();
        let scan = cx.background_spawn(async move { fixable(&scanned, &papers, &known) });
        self._formulas = Some(cx.spawn(async move |this, cx| {
            let fixable = scan.await;
            this.update(cx, |this, cx| {
                if this.load_generation == generation && this.root.as_ref() == Some(&root) {
                    this.fixable_formulas = fixable;
                    cx.notify();
                }
            })
            .ok();
        }));
    }
}

fn fixable(root: &Path, papers: &[PaperSummary], known: &Fixable) -> Fixable {
    papers
        .iter()
        .filter(|paper| paper.has_full_text)
        .map(|paper| {
            let id = &paper.arxiv_id;
            let text = root.join(".research/papers").join(id).join("paper.md");
            let stamp = fs::metadata(text)
                .ok()
                .and_then(|file| Some((file.modified().ok()?, file.len())));
            let fixes = match known.get(id) {
                Some(&(seen, fixes)) if seen == stamp => fixes,
                _ => core_papers::can_fix_formulas(root, id),
            };
            (id.clone(), (stamp, fixes))
        })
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
