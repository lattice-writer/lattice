//! A frame a key asks for is presented with the key's own Core Animation
//! transaction instead of at the window's `CAMetalDisplayLink`'s next update.
//!
//! A link update hands out a drawable to be shown at the update's
//! `targetPresentationTimestamp`, which on macOS 14 through 27 is three
//! refreshes after the update arrives (one to the update's `targetTimestamp`,
//! then the link's `preferredFrameLatency` of two; setting it to one is
//! accepted and ignored). A key waits for the next update and then for those
//! three refreshes, so a typed letter reached the screen about 63 ms after the
//! key at 60 Hz, a frame later than a WKWebView's page in the same window,
//! although GPUI had drawn it within 2 ms of the update.
//!
//! When handling a key makes GPUI ask for a frame, the view is marked as
//! needing display, so AppKit calls `displayLayer:` before it commits the
//! transaction the key runs in. That path (`window.rs`'s `display_layer`,
//! which a resize already takes) detaches the link, draws into the layer's
//! `nextDrawable` and presents it with the transaction, then attaches a new
//! link: the letter shows at the next composite, about 40 ms after the key on
//! the same machine.
//! Frames that no key asked for (animations, scrolling, a reparse's
//! highlights) keep the link's pacing.
//!
//! A drawable the link handed out before the key is either drawn already and
//! committed, so it is shown before the key's frame, or released unused when
//! the link is detached, so nothing older is shown after the key's frame.

use std::cell::Cell;

use objc2::runtime::AnyObject;
use objc2_app_kit::NSView;

/// Whether a key is being handled, and whether GPUI asked for a frame while
/// it was. Kept on a window's `MetalFrames`, which GPUI's frame waker reaches.
#[derive(Default)]
pub(crate) struct KeyWake {
    depth: Cell<u32>,
    woken: Cell<bool>,
}

impl KeyWake {
    /// GPUI asked for a frame.
    pub(crate) fn woke(&self) {
        if self.depth.get() > 0 {
            self.woken.set(true);
        }
    }

    fn begin(&self) {
        self.depth.set(self.depth.get() + 1);
    }

    /// Ends one key's handling; true when the outermost key asked for a frame.
    fn end(&self) -> bool {
        let depth = self.depth.get().saturating_sub(1);
        self.depth.set(depth);
        depth == 0 && self.woken.replace(false)
    }
}

/// Held while a key is handled (`handle_key_event`, which the input method's
/// insertions run inside); on drop, marks the view as needing display when the
/// key asked for a frame.
pub(crate) struct KeyPresent {
    frames: std::rc::Rc<crate::MetalFrames>,
    view: *const AnyObject,
}

impl KeyPresent {
    /// `None` when the window is paced by a `CVDisplayLink` (before macOS
    /// 14), whose frames are not held back this way.
    pub(crate) fn begin(
        frames: Option<std::rc::Rc<crate::MetalFrames>>,
        view: &AnyObject,
    ) -> Option<Self> {
        let frames = frames?;
        frames.key_wake().begin();
        Some(Self { frames, view })
    }
}

impl Drop for KeyPresent {
    fn drop(&mut self) {
        if self.frames.key_wake().end() {
            // SAFETY: the view outlives the key event it is handling.
            let view = unsafe { &*self.view.cast::<NSView>() };
            view.setNeedsDisplay(true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::KeyWake;

    #[test]
    fn only_a_wake_during_a_key_presents() {
        let wake = KeyWake::default();
        wake.woke();
        wake.begin();
        assert!(!wake.end());
        wake.begin();
        wake.woke();
        assert!(wake.end());
        wake.begin();
        assert!(!wake.end());
    }

    #[test]
    fn a_nested_key_presents_once_at_the_outermost_end() {
        let wake = KeyWake::default();
        wake.begin();
        wake.begin();
        wake.woke();
        assert!(!wake.end());
        assert!(wake.end());
    }
}
