//! What an island's owner draws over and around its shown page: the shape
//! the page is cut to ([`IslandShape`]) and a GPUI surface above it
//! ([`crate::OverIsland`]).

use std::{cell::RefCell, rc::Rc};

use gpui::{App, Window};

use super::Island;
use crate::masked::IslandShape;

impl Island {
    /// The page's shape, for its owner to write each frame as it lays out
    /// what must show through the page ([`IslandShape`]); none keeps the
    /// page's rectangle.
    pub fn shape(&self) -> Rc<RefCell<Option<IslandShape>>> {
        self.shape.clone()
    }

    /// A GPUI surface standing above the shown page, for what its owner
    /// draws over the page ([`crate::OverIsland`]): gpui-fast stands a page
    /// hosted in a dialog above everything else the dialog draws, and takes
    /// every press in the page's rectangle for the page
    /// (`fast/composition.rs`). The surface is a child of the page's own, so
    /// it moves and clips with it, and is made the first time it is asked
    /// for. None while the page is not shown, and where the page has no
    /// composition surface (only macOS has one).
    pub(crate) fn surface_above(
        &mut self,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<gpui::CompositionSurfaceId> {
        let shown = self.revealed && self.page_ready && self.active && !self.stepped_aside;
        let webview = self.webview.as_ref().filter(|_| shown)?.read(cx);
        if !webview.visible() {
            return None;
        }
        let page = webview.composition_surface()?;
        let handle = window.window_handle();
        if let Some(above) = &self.above
            && above.page == page
            && above.window == handle
        {
            return Some(above.surface);
        }
        if let Some(stale) = self.above.take() {
            stale.remove(cx);
        }
        let surface = window
            .enable_window_composition()
            .and_then(|composition| composition.create_gpui_surface(Some(page)))
            .map_err(|error| {
                log::warn!("{}: no surface above the page: {error:#}", self.config.name)
            })
            .ok()?
            .id();
        self.above = Some(Above {
            window: handle,
            page,
            surface,
        });
        Some(surface)
    }
}

/// A GPUI surface over an island's page, in the window it was made in.
pub(super) struct Above {
    pub(super) window: gpui::AnyWindowHandle,
    pub(super) page: gpui::CompositionSurfaceId,
    pub(super) surface: gpui::CompositionSurfaceId,
}

impl Above {
    /// Remove the surface once the current update is over (the window may
    /// be the one being updated). A page torn down before it leaves its
    /// children at the top of the window's surfaces, empty.
    pub(super) fn remove(self, cx: &mut App) {
        cx.defer(move |cx| {
            self.window
                .update(cx, |_, window, _| {
                    window
                        .enable_window_composition()
                        .and_then(|composition| composition.remove_surface(self.surface))
                })
                .ok();
        });
    }
}
