//! Fix formulas, a stored paper's row menu, offered while its text still
//! holds formulas an earlier converter wrote twice.

use std::path::Path;

use gpui::WeakEntity;
use gpui_kit::component::menu::PopupMenuItem;
use lattice_core::papers::{self as core_papers, PaperSummary};
use lattice_i18n::t;
use lattice_ui::Icon;

use super::{PapersEvent, PapersPanel};

pub(super) fn fixable(root: Option<&Path>, paper: &PaperSummary) -> bool {
    root.is_some_and(|root| core_papers::can_fix_formulas(root, &paper.arxiv_id))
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
