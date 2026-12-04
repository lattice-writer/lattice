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
//! the same machine. Frames that no key asked for (animations, scrolling, a
//! reparse's highlights) keep the link's pacing.
//!
//! A drawable the link already committed is shown at its own target time,
//! which detaching the link does not cancel. So while one is still waiting to
//! be shown (a key arriving within about 50 ms of the previous key's follow-up
//! frame, a key repeat, typing while a scroll animates), the key keeps the
//! link's pacing: its frame presented with the transaction would reach the
//! screen first, and the older frame would then replace it for a refresh.
//!
//! Only key events take this path: text an input method inserts outside one
//! (dictation, the character viewer, a candidate picked with the mouse) keeps
//! the link's pacing, as does a key that arrives while the window already
//! waits for a frame, since GPUI then asks for none. Windows paced by a
//! `CVDisplayLink` (before macOS 14, or with `GPUI_LAB_IGNORE_OCCLUSION`)
//! behave as upstream.

use std::cell::Cell;

use objc2::runtime::AnyObject;
use objc2_app_kit::NSView;

unsafe extern "C" {
    /// Host time in seconds, the clock of `targetPresentationTimestamp`.
    fn CACurrentMediaTime() -> f64;
}

/// Whether a key is being handled, whether GPUI asked for a frame while it
/// was, and when the last frame the link committed is shown. Kept on a
/// window's `MetalFrames`, which GPUI's frame waker reaches.
#[derive(Default)]
pub(crate) struct KeyWake {
    depth: Cell<u32>,
    woken: Cell<bool>,
    link_shows_at: Cell<f64>,
}

impl KeyWake {
    /// GPUI asked for a frame.
    pub(crate) fn woke(&self) {
        if self.depth.get() > 0 {
            self.woken.set(true);
        }
    }

    /// The link committed a frame to be shown at `at` (host seconds).
    pub(crate) fn link_presents_at(&self, at: f64) {
        self.link_shows_at.set(self.link_shows_at.get().max(at));
    }

    fn begin(&self) {
        self.depth.set(self.depth.get() + 1);
    }

    /// Ends one key's handling at host time `now`; true when the outermost
    /// key asked for a frame and no frame the link committed is still to be
    /// shown.
    fn end(&self, now: f64) -> bool {
        let depth = self.depth.get().saturating_sub(1);
        self.depth.set(depth);
        depth == 0 && self.woken.replace(false) && now >= self.link_shows_at.get()
    }
}

/// Held while a key is handled (`handle_key_event`, inside which the input
/// method inserts and marks the key's text); on drop, marks the view as
/// needing display when the key asked for a frame.
pub(crate) struct KeyPresent<'a> {
    frames: std::rc::Rc<crate::MetalFrames>,
    view: &'a AnyObject,
}

impl<'a> KeyPresent<'a> {
    /// `None` when the window is paced by a `CVDisplayLink`, whose frames
    /// are not held back this way.
    pub(crate) fn begin(
        frames: Option<std::rc::Rc<crate::MetalFrames>>,
        view: &'a AnyObject,
    ) -> Option<Self> {
        let frames = frames?;
        frames.key_wake().begin();
        Some(Self { frames, view })
    }
}

impl Drop for KeyPresent<'_> {
    fn drop(&mut self) {
        if self.frames.key_wake().end(unsafe { CACurrentMediaTime() }) {
            // SAFETY: `view` is the GPUI view handling this key.
            let view = unsafe { &*(self.view as *const AnyObject).cast::<NSView>() };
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
        assert!(!wake.end(1.0));
        wake.begin();
        wake.woke();
        assert!(wake.end(1.0));
        wake.begin();
        assert!(!wake.end(1.0));
    }

    #[test]
    fn a_nested_key_presents_once_at_the_outermost_end() {
        let wake = KeyWake::default();
        wake.begin();
        wake.begin();
        wake.woke();
        assert!(!wake.end(1.0));
        assert!(wake.end(1.0));
    }

    #[test]
    fn a_key_waits_while_a_link_frame_is_still_to_be_shown() {
        let wake = KeyWake::default();
        wake.link_presents_at(2.0);
        wake.begin();
        wake.woke();
        assert!(!wake.end(1.9));
        wake.begin();
        wake.woke();
        assert!(wake.end(2.0));
    }
}
