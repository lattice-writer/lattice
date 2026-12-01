//! The card a float's row shows under the pointer: the same card the editor
//! opens over a `\ref{}` (`lattice_editor::latex::reference_card`), built
//! from the project's index rather than from an editor's buffer, so a
//! figure's image, its caption, what the last build numbered it and the file
//! it is in read exactly as they do there.

use gpui::{AnyElement, App, EntityId, IntoElement, ParentElement as _, Styled as _, div, px};
use lattice_editor::{ProjectIndex, latex::reference_card};

use super::Float;

/// The card for `float`, `width` wide at most.
pub fn preview(
    float: &Float,
    index: &gpui::WeakEntity<ProjectIndex>,
    redraw: EntityId,
    max_width: gpui::Pixels,
    cx: &App,
) -> AnyElement {
    let reference = index
        .upgrade()
        .and_then(|index| index.read(cx).reference(&float.label).cloned());
    match reference {
        // A label the index no longer holds (the file changed under the
        // panel): the row's own words, not a stale card.
        None => div()
            .w(px(360.).min(max_width))
            .child(float.label.clone())
            .into_any_element(),
        Some(reference) => reference_card::card_for(&reference, index, redraw, max_width, cx),
    }
}
