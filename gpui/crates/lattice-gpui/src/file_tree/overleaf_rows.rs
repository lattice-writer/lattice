//! What the tree says of Overleaf sync in a linked project (LATA-171): the
//! quiet mark on a row the writer's `.overleafignore` leaves out, and the
//! row menu's Don't sync to Overleaf / Sync to Overleaf again, which write
//! that file (`OverleafBridge::set_synced`).

use std::{collections::HashSet, rc::Rc};

use gpui::{Context, WeakEntity};
use gpui_kit::component::tree::TreeItem;
use lattice_core::overleaf::OverleafIgnore;
use lattice_i18n::t;
use lattice_ui::{
    Icon,
    components::{Menu, MenuAction},
};

use super::{FileTreeEvent, FileTreePanel};

/// The rows to mark as not syncing: each one the rules leave out whose
/// folder they don't, so a folder left out is marked once, not with every
/// row inside it.
pub(super) fn excluded_rows(items: &[TreeItem], ignore: &OverleafIgnore) -> HashSet<String> {
    fn walk(items: &[TreeItem], ignore: &OverleafIgnore, out: &mut HashSet<String>) {
        for item in items {
            let id = item.id.to_string();
            if ignore.matches(&id, item.is_folder()) {
                out.insert(id);
                continue;
            }
            walk(&item.children, ignore, out);
        }
    }
    let mut out = HashSet::new();
    walk(items, ignore, &mut out);
    out
}

impl FileTreePanel {
    /// The project's `.overleafignore` while it is linked, or `None`: the
    /// marks and menu items follow it.
    pub fn set_overleaf(&mut self, rules: Option<OverleafIgnore>, cx: &mut Context<Self>) {
        if self.overleaf == rules {
            return;
        }
        self.overleaf = rules;
        self.rebuild(cx);
        self.redraw_rows(cx);
    }

    /// Mark `items` from the rules (see [`excluded_rows`]).
    pub(super) fn mark_excluded(&mut self, items: &[TreeItem]) {
        self.excluded = Rc::new(
            (self.overleaf.as_ref())
                .map(|ignore| excluded_rows(items, ignore))
                .unwrap_or_default(),
        );
    }

    /// The row menu's Overleaf item for `path`, in a linked project.
    pub(super) fn overleaf_item(
        view: &WeakEntity<Self>,
        path: &str,
        folder: bool,
        menu: Menu,
        cx: &gpui::App,
    ) -> Menu {
        let choice = view
            .upgrade()
            .and_then(|this| this.read(cx).overleaf_choice(path, folder));
        let Some(sync) = choice else {
            return menu;
        };
        let (label, icon) = if sync {
            (t!("Sync to Overleaf again"), Icon::CLOUD_UPLOAD)
        } else {
            (t!("Don't sync to Overleaf"), Icon::CLOUD_OFF)
        };
        let view = view.clone();
        let path = path.to_string();
        menu.item(
            MenuAction::new(label, move |_, cx| {
                let path = path.clone();
                view.update(cx, |_, cx| {
                    cx.emit(FileTreeEvent::OverleafSync { path, folder, sync })
                })
                .ok();
            })
            .icon(icon),
        )
    }

    /// What the row menu's Overleaf item for `path` does: `Some(true)`
    /// syncs it again, `Some(false)` stops syncing it; `None` in a project
    /// not linked to Overleaf, whose menu has no such item.
    fn overleaf_choice(&self, path: &str, folder: bool) -> Option<bool> {
        (self.overleaf.as_ref()).map(|ignore| ignore.matches(path, folder))
    }

    /// Choose the row menu's Overleaf item for `path`, for a scenario: what
    /// it emits, and its label; `None` where the menu has no such item.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn overleaf_from_menu(
        &mut self,
        path: &str,
        folder: bool,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        let sync = self.overleaf_choice(path, folder)?;
        let path = path.to_string();
        cx.emit(FileTreeEvent::OverleafSync { path, folder, sync });
        Some(if sync {
            t!("Sync to Overleaf again").to_string()
        } else {
            t!("Don't sync to Overleaf").to_string()
        })
    }

    /// Whether the row at `path` is marked as not syncing, for a scenario.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn marked_not_synced(&self, path: &str) -> bool {
        self.excluded.contains(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_left_out_is_marked_once_and_a_file_by_itself() {
        let items = vec![
            TreeItem::new("notes", "notes")
                .folder(true)
                .children(vec![TreeItem::new("notes/a.tex", "a.tex")]),
            TreeItem::new("data", "data").folder(true).children(vec![
                TreeItem::new("data/run.csv", "run.csv"),
                TreeItem::new("data/keep.txt", "keep.txt"),
            ]),
            TreeItem::new("main.tex", "main.tex"),
        ];
        let ignore = OverleafIgnore::parse(b"/notes/\n*.csv\n");
        let marked = excluded_rows(&items, &ignore);
        assert_eq!(
            marked,
            HashSet::from(["notes".to_string(), "data/run.csv".to_string()])
        );
    }
}
