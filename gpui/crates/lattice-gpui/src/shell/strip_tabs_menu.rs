//! The strip's own controls (`skin.rs`'s `strip_scrollbar` and
//! `strip_overflow`): the thin bar over the tabs' room, and the one menu that
//! lists every tab of a panel, the one in front checked, so a tab past the
//! strip's edge is a click or a key away without scrolling to it. The menu
//! takes the arrows, Home and End and Enter, and choosing a tab brings it
//! forward as a press on its tab does (`Shell::select_view`).

use std::{cell::Cell, rc::Rc};

use gpui::{Anchor, AnyElement, App, IntoElement, ParentElement as _, Styled as _, div, px};
use lattice_i18n::t;
use lattice_ui::{
    Icon,
    components::{IconButton, MenuAction as Item, MenuPopover, TAB_RADIUS},
    dock::strip,
    scrollbar::{FluidScrollbar, ScrollbarFeel},
};
use trellis::runtime::engine::frame::{PanelFrame, TabFrame};

use super::skin::{LatticeSkin, StripThumbs, hash};

/// Every tab of `panel` in one menu, `None` for a panel with a single tab.
pub(super) fn every_tab(
    skin: &LatticeSkin,
    panel: &PanelFrame,
    tabs: &[TabFrame],
    cx: &mut App,
) -> Option<AnyElement> {
    if tabs.len() < 2 {
        return None;
    }
    let (surface, _) = skin.surface_of(&panel.selected, cx);
    let shell = skin.shell();
    let items: Vec<(String, gpui::SharedString, bool)> = tabs
        .iter()
        .map(|tab| {
            (
                tab.view_id.clone(),
                skin.texts.label(&tab.view_id, &tab.title),
                tab.selected,
            )
        })
        .collect();
    let id = hash(&panel.id);
    let button = MenuPopover::new(
        ("lattice-strip-tabs-popover", id),
        IconButton::new(("lattice-strip-tabs", id), Icon::CHEVRON_DOWN)
            .frame(strip::MENU_WIDTH, px(28.))
            .radius(TAB_RADIUS)
            .surface(surface)
            .tooltip(t!("Every open tab")),
        move |menu, _, _| {
            let mut menu = menu;
            for (view, title, selected) in &items {
                let shell = shell.clone();
                let view = view.clone();
                let item = Item::new(title.clone(), move |window, cx| {
                    shell
                        .update(cx, |shell, cx| shell.select_view(&view, window, cx))
                        .ok();
                });
                menu = menu.item(if *selected { item.checked(true) } else { item });
            }
            menu
        },
    )
    .anchor(Anchor::TopRight);
    Some(
        div()
            .flex_none()
            .child(button)
            .children(lattice_ui::parity::probe(format!(
                "strip/tabs/{}",
                panel.id
            )))
            .into_any_element(),
    )
}

/// The bar over a panel's tab list: the app's thin bar, laid inside the
/// list's own box and scrolling with its handle.
pub(super) fn bar(
    panel: &PanelFrame,
    handle: gpui::ScrollHandle,
    thumbs: &StripThumbs,
    _cx: &mut App,
) -> Option<AnyElement> {
    let id = hash(&panel.id);
    let drawn = thumbs
        .borrow_mut()
        .entry(panel.id.clone())
        .or_insert_with(|| Rc::new(Cell::new(None)))
        .clone();
    Some(
        FluidScrollbar::horizontal(("lattice-strip-bar", id), &handle)
            .feel(ScrollbarFeel::AREA)
            .drawn_thumb(drawn)
            .into_any_element(),
    )
}
