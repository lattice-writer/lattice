//! Fetch web page again, a stored web page's row menu: the page is converted
//! anew over the stored text, which lattice-core keeps as `paper.legacy.md`.

use std::path::Path;

use gpui::{Context, WeakEntity};
use gpui_kit::component::menu::PopupMenuItem;
use lattice_core::papers::{self as core_papers, PaperSummary};
use lattice_i18n::t;
use lattice_ui::Icon;

use super::{PapersEvent, PapersPanel, model::paper_key};
pub(super) fn refetchable(root: Option<&Path>, paper: &PaperSummary) -> bool {
    root.is_some_and(|root| core_papers::can_refetch_web_page(root, &paper.arxiv_id))
}

pub(super) fn menu_item(view: WeakEntity<PapersPanel>, paper: PaperSummary) -> PopupMenuItem {
    PopupMenuItem::new(t!("Fetch web page again"))
        .icon(Icon::REFRESH.kit())
        .on_click(move |_, _, cx| {
            view.update(cx, |_, cx| {
                cx.emit(PapersEvent::Refetch(Box::new(paper.clone())))
            })
            .ok();
        })
}

impl PapersPanel {
    /// The download behind the menu item, the editors' edits saved already.
    pub(crate) fn refetch_saved(&mut self, paper: PaperSummary, cx: &mut Context<Self>) {
        let key = paper_key(&paper);
        if self.fetching.cancels.contains_key(&key) {
            return;
        }
        self.fetching.again.insert(key);
        self.fetch(paper, cx);
    }
}
