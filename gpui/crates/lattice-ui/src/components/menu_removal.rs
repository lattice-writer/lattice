//! The end of a menu row: its secondary glyph and its ×, which removes what
//! the row shows. Delete on the lit row runs the removal too, and the menu
//! stays open, since the rows around it are still being picked from.

use std::rc::Rc;

use gpui::{
    AnyElement, App, ElementId, IntoElement as _, ParentElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _, px,
};
use gpui_kit::component::Selectable as _;

use super::{menu_action::MenuAction, menu_list::Action0};
use crate::{components::IconButton, icons::ICON_SMALL};

/// Closes the menu, then runs an action.
pub(super) type RunAction = Rc<dyn Fn(&Action0, &mut Window, &mut App)>;

/// What a row's end needs from the list around it.
pub(super) struct EndOfRow {
    /// The keys are on the secondary glyph.
    pub keyed: bool,
    /// The row is lit: the pointer is over it or the keys are on it.
    pub lit: bool,
    pub id: ElementId,
    pub run: RunAction,
}

/// The accessory a row ends with, or none. The × shows only while the row
/// is lit but its slot stays, so the row's end does not shift as the pointer
/// crosses the list.
pub(super) fn end_of_row(action: &MenuAction, ix: usize, end: EndOfRow) -> Option<AnyElement> {
    let secondary = action.secondary.as_ref().map(|secondary| {
        let (run, runner) = (secondary.run.clone(), end.run.clone());
        IconButton::new(end.id.clone(), secondary.icon)
            .frame(px(22.), px(22.))
            .icon_size(ICON_SMALL)
            .radius(px(4.))
            .my(px(-1.))
            .disabled(action.disabled)
            .selected(end.keyed)
            .tooltip(secondary.label.clone())
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                runner(&run, window, cx);
            })
    });
    let removal = action.removal.as_ref().map(|removal| {
        let run = removal.run.clone();
        div().flex_none().w(px(22.)).h(px(22.)).my(px(-1.)).when(
            end.lit && !action.disabled,
            |slot| {
                slot.child(
                    IconButton::new(("menu-removal", ix), removal.icon)
                        .frame(px(22.), px(22.))
                        .icon_size(ICON_SMALL)
                        .radius(px(4.))
                        .tooltip(removal.label.clone())
                        .on_click(move |_, window, cx| {
                            cx.stop_propagation();
                            run(window, cx);
                        }),
                )
            },
        )
    });
    match (secondary, removal) {
        (Some(secondary), Some(removal)) => Some(
            div()
                .flex()
                .items_center()
                .gap(px(2.))
                .child(secondary)
                .child(removal)
                .into_any_element(),
        ),
        (Some(secondary), None) => Some(secondary.into_any_element()),
        (None, Some(removal)) => Some(removal.into_any_element()),
        (None, None) => None,
    }
}

/// What Delete runs on a row: its removal, unless the row is disabled.
pub(super) fn removal_run(action: &MenuAction) -> Option<Action0> {
    let removal = action.removal.as_ref().filter(|_| !action.disabled)?;
    Some(removal.run.clone())
}
