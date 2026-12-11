//! A window kept composing for as long as its owner needs it to.
//!
//! gpui-fast presents a window's whole scene on its base surface until the
//! window holds a native surface, which a page's first webview adds
//! (`fast/composition.rs`, `splits`). From then on the scene is split: what
//! deferred draws (a dialog and its scrim) paint moves to the overlay
//! surface, a layer of its own. When that happens under an open dialog, the
//! base layer loses the dialog and the overlay layer gains it in two
//! presentations, and the window can show the dialog twice or not at all for
//! a frame. An owner about to open a dialog that may bring a page holds an
//! anchor first, so the dialog is on the overlay surface from its first
//! frame and a page arriving later changes nothing about where it is drawn.
//!
//! The anchor is an empty native surface with no size: it draws and takes
//! nothing. macOS only, where the window composes; elsewhere it holds nothing.

use gpui::{AnyWindowHandle, App, CompositionSurfaceId, Window};

/// A held native surface in one window; give it back with
/// [`CompositionAnchor::release`].
pub struct CompositionAnchor {
    window: AnyWindowHandle,
    surface: CompositionSurfaceId,
}

impl CompositionAnchor {
    /// Hold `window` composing, or `None` where it cannot.
    #[cfg(target_os = "macos")]
    pub fn hold(window: &mut Window) -> Option<Self> {
        let surface = window
            .enable_window_composition()
            .and_then(|composition| composition.create_native_surface())
            .map_err(|error| log::warn!("no composition anchor: {error:#}"))
            .ok()?
            .id();
        Some(Self {
            window: window.window_handle(),
            surface,
        })
    }

    #[cfg(not(target_os = "macos"))]
    pub fn hold(_: &mut Window) -> Option<Self> {
        None
    }

    /// Give the surface back once the current update is over (the window may
    /// be the one being updated).
    pub fn release(self, cx: &mut App) {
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
