//! When a renderer's frames reach the screen, so that every layer of a
//! composed window shows its part of a frame on the same refresh.
//!
//! A window's own renderer draws into the drawables its `CAMetalDisplayLink`
//! hands out, and each is shown at the link update's
//! `targetPresentationTimestamp`, a few refreshes after the update. The
//! renderers of the window's other GPUI surfaces (the overlay over a webview,
//! a surface over a page) draw into their layers' `nextDrawable` and used to
//! present it as soon as it was rendered: two refreshes before the window's
//! own part of the same frame. Wherever content moved between the base layer
//! and an overlay, the window showed both halves of two different frames: a
//! dialog's dimming drawn on both layers for two refreshes when the first
//! webview split the window, and on neither when the last one went.
//!
//! [`MetalRenderer::present_at`] gives an overlay renderer the time the base
//! frame it belongs to is shown, and its drawable is presented for that time
//! (`presentDrawable:atTime:`). [`MetalRenderer::draw_cleared`] takes a
//! layer's content off screen with the frame that no longer draws on it, and
//! returns the [`PresentedFrame`] its owner waits for before it removes the
//! layer.

use objc2::{msg_send, rc::Retained, runtime::ProtocolObject};
use objc2_metal::{MTLCommandBuffer, MTLDrawable};
use objc2_quartz_core::CAMetalDrawable;

use crate::metal_renderer::MetalRenderer;

/// How a renderer presents the frames it draws outside a Core Animation
/// transaction.
#[derive(Default)]
pub(crate) struct Presentation {
    /// The host time (seconds, `CACurrentMediaTime`'s clock) the next frame is
    /// shown at; `None` presents it as soon as it is rendered.
    at: Option<f64>,
    /// Whether to keep the drawable of the next frame, for
    /// [`MetalRenderer::draw_cleared`].
    keep: bool,
    kept: Option<Retained<ProtocolObject<dyn CAMetalDrawable>>>,
}

/// A frame a renderer presented, kept to learn when it reached the screen.
pub struct PresentedFrame(Retained<ProtocolObject<dyn CAMetalDrawable>>);

impl PresentedFrame {
    /// Whether the frame has been shown. A frame the system skipped, or one
    /// still waiting for its time, reads as not shown.
    pub fn is_shown(&self) -> bool {
        // `presentedTime` is MTLDrawable's, bound by objc2-metal only with a
        // feature this crate does not build; 0 means not (yet) presented.
        let drawable: &ProtocolObject<dyn MTLDrawable> = ProtocolObject::from_ref(&*self.0);
        // SAFETY: `presentedTime` takes no arguments and returns a CFTimeInterval.
        let presented_at: f64 = unsafe { msg_send![drawable, presentedTime] };
        presented_at > 0.
    }
}

impl MetalRenderer {
    /// Show the frames drawn from now on at host time `at`, the time the
    /// frame of the window they are part of is shown, or as soon as they are
    /// rendered (`None`). Frames presented with a Core Animation transaction
    /// ([`Self::set_presents_with_transaction`]) are shown with it either way.
    pub fn present_at(&mut self, at: Option<f64>) {
        self.fast_present.at = at;
    }

    /// Draw a transparent frame, presented as [`Self::present_at`] says, and
    /// return it, so the caller can tell when the layer shows nothing.
    pub fn draw_cleared(&mut self) -> Option<PresentedFrame> {
        let mut scene = gpui::Scene::default();
        scene.finish();
        self.fast_present.keep = true;
        self.draw(&scene);
        self.fast_present.keep = false;
        self.fast_present.kept.take().map(PresentedFrame)
    }
}

/// `MetalRenderer::draw`'s present outside a transaction: at the time
/// [`MetalRenderer::present_at`] set, if any.
pub(crate) fn present(
    renderer: &MetalRenderer,
    command_buffer: &ProtocolObject<dyn MTLCommandBuffer>,
    drawable: &ProtocolObject<dyn CAMetalDrawable>,
) {
    let drawable_ref: &ProtocolObject<dyn MTLDrawable> = ProtocolObject::from_ref(drawable);
    match renderer.fast_present.at {
        // `presentDrawable:atTime:` is bound by objc2-metal only with a
        // feature this crate does not build.
        // SAFETY: the drawable is valid and the time is a CFTimeInterval.
        Some(at) => unsafe {
            let _: () = msg_send![command_buffer, presentDrawable: drawable_ref, atTime: at];
        },
        None => command_buffer.presentDrawable(drawable_ref),
    }
}

/// Called with every drawable `MetalRenderer::draw` presented.
pub(crate) fn presented(
    renderer: &mut MetalRenderer,
    drawable: &Retained<ProtocolObject<dyn CAMetalDrawable>>,
) {
    if renderer.fast_present.keep {
        renderer.fast_present.kept = Some(drawable.clone());
    }
}
