//! Every island in the app, for what concerns them all at once: dock drags,
//! the layout changes that may take one off screen, and the hibernation
//! delay the scripted checks shorten.

use std::time::Duration;

use gpui::{App, Entity, WeakEntity, Window};

use crate::island::Island;

/// How many hidden pages of the islands that [`Island::keep_recent`] stay
/// built. Hibernation also rebuilds a page in about 400 ms, so three covers
/// the tabs a person flips between without holding a webview per tab.
pub const KEEP_HIDDEN: usize = 3;

/// Every island in the app, for what concerns them all at once.
#[derive(Default)]
pub(crate) struct Registry {
    islands: Vec<WeakEntity<Island>>,
    hibernate_after: Option<Duration>,
}

impl gpui::Global for Registry {}

impl Registry {
    pub(crate) fn add(island: WeakEntity<Island>, cx: &mut App) {
        let registry = cx.default_global::<Registry>();
        registry.islands.retain(|island| island.upgrade().is_some());
        registry.islands.push(island);
    }

    /// Hibernate the hidden built pages of the islands that ask
    /// ([`Island::keep_recent`]) beyond the [`KEEP_HIDDEN`] newest.
    pub(crate) fn trim_hidden(cx: &mut App) {
        let Some(registry) = cx.try_global::<Registry>() else {
            return;
        };
        let mut hidden: Vec<_> = registry
            .islands
            .iter()
            .filter_map(|island| {
                let entity = island.upgrade()?;
                let at = entity.read(cx).kept_hidden_since()?;
                Some((at, entity))
            })
            .collect();
        hidden.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
        for (_, island) in hidden.into_iter().skip(KEEP_HIDDEN) {
            island.update(cx, |island, cx| island.hibernate(cx));
        }
    }

    /// Every island still alive.
    pub(crate) fn islands(cx: &App) -> Vec<Entity<Island>> {
        cx.try_global::<Registry>()
            .map(|registry| {
                registry
                    .islands
                    .iter()
                    .filter_map(WeakEntity::upgrade)
                    .collect()
            })
            .unwrap_or_default()
    }

    pub(crate) fn hibernate_after(cx: &App) -> Option<Duration> {
        cx.try_global::<Registry>()
            .and_then(|registry| registry.hibernate_after)
    }
}

/// The island GPUI's keyboard focus is on, for the Edit menu's Undo and
/// Redo, which a press of ⌘Z in a page arrives as ([`Island::undo`]).
pub fn focused_island(window: &Window, cx: &App) -> Option<Entity<Island>> {
    cx.try_global::<Registry>()?
        .islands
        .iter()
        .filter_map(WeakEntity::upgrade)
        .find(|island| island.read(cx).focused(window, cx))
}

/// While a dock panel is dragged, every island steps aside: the page would
/// cover the drop targets, which are GPUI's, under it, and swallow the drag.
pub fn set_dock_dragging(dragging: bool, cx: &mut App) {
    let islands: Vec<_> = cx
        .try_global::<Registry>()
        .map(|registry| registry.islands.clone())
        .unwrap_or_default();
    for island in islands {
        island
            .update(cx, |island, cx| island.set_stepped_aside(dragging, cx))
            .ok();
    }
}

/// After the window's next frame, have each of its islands check that it is
/// still drawn: the shell calls this after every layout change (a panel
/// maximized, a group zoomed, a workspace switched).
pub fn check_drawn_after_frame(window: &mut Window, _: &mut App) {
    let handle = window.window_handle();
    window.on_next_frame(move |window, cx| {
        let islands: Vec<_> = cx
            .try_global::<Registry>()
            .map(|registry| registry.islands.clone())
            .unwrap_or_default();
        for island in islands {
            island
                .update(cx, |island, cx| {
                    if island.window == handle {
                        island.check_drawn(window, cx);
                    }
                })
                .ok();
        }
    });
}

/// Shorten the hidden period before islands hibernate, for the scripted
/// checks (`None` restores each island's own delay).
pub fn set_hibernate_after(after: Option<Duration>, cx: &mut App) {
    cx.default_global::<Registry>().hibernate_after = after;
}
