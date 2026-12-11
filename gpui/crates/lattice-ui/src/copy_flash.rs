//! "Copied" for a control the code cannot hold state in: a chip in a list row,
//! an icon button in a panel built by a view that has no window at hand.
//!
//! A control that stays on screen shows its copy mark as a green check for
//! [`COPIED_FOR`] after a click (`src/components/copy-button.tsx`). Where the
//! control is a [`crate::components::CopyButton`] it keeps that state itself;
//! everywhere else the click records the control's `key` here and the draw
//! asks [`active`]. One global, because the click handler and the draw do
//! not share a view the way a keyed state would need.

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use crate::{ActiveLattice as _, icons::Icon};
use gpui::{App, Global, Hsla, Pixels, SharedString};

/// How long the check stays (`COPIED_FOR`).
pub const COPIED_FOR: Duration = Duration::from_millis(1600);

#[derive(Default)]
struct Flashes(HashMap<SharedString, Instant>);

impl Global for Flashes {}

/// Start (or restart) `key`'s check, and redraw when it is due to end.
pub fn mark(key: impl Into<SharedString>, cx: &mut App) {
    let key = key.into();
    let now = Instant::now();
    let flashes = cx.default_global::<Flashes>();
    flashes
        .0
        .retain(|_, at| now.duration_since(*at) < COPIED_FOR);
    flashes.0.insert(key, now);
    cx.refresh_windows();
    cx.spawn(async move |cx| {
        // A touch past the end, so the redraw finds the check expired.
        cx.background_executor()
            .timer(COPIED_FOR + Duration::from_millis(30))
            .await;
        cx.update(|cx| cx.refresh_windows());
    })
    .detach();
}

/// Whether `key` was copied within [`COPIED_FOR`].
pub fn active(key: &str, cx: &App) -> bool {
    cx.try_global::<Flashes>()
        .and_then(|flashes| flashes.0.get(key))
        .is_some_and(|at| at.elapsed() < COPIED_FOR)
}

/// The copy mark, or the green check while `key`'s copy is showing.
pub fn mark_icon(key: &str, size: Pixels, rest: Hsla, cx: &App) -> gpui::AnyElement {
    use gpui::IntoElement as _;
    if active(key, cx) {
        Icon::CHECK
            .element(size, cx.palette().success)
            .into_any_element()
    } else {
        Icon::COPY.element(size, rest).into_any_element()
    }
}

/// An icon-only copy button: its copy mark becomes a check, and its tooltip
/// reads Copied, for [`COPIED_FOR`] after it copies `text`.
pub fn icon_button(
    id: &'static str,
    text: String,
    tooltip: impl Into<SharedString>,
    cx: &App,
) -> crate::components::IconButton {
    let done = active(&text, cx);
    let rest = cx.palette().text_secondary;
    crate::components::IconButton::new(id, Icon::COPY)
        .content(mark_icon(&text, gpui::px(14.), rest, cx))
        .tooltip(if done {
            SharedString::from(lattice_i18n::t!("Copied"))
        } else {
            tooltip.into()
        })
        .on_click(move |_, _, cx| {
            mark(text.clone(), cx);
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.clone()));
        })
}
