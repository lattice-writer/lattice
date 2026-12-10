//! A GPUI surface leaves the window with the frame that stops drawing it.
//!
//! When the composition drops a GPUI surface (the overlay, once the last
//! native view is gone), the window's own layer takes over what the surface
//! drew, in a frame shown a few refreshes after it is drawn (gpui_apple's
//! `fast::present`). Removing the surface's view at once took its content off
//! screen at the next commit, before that frame: a dialog drawn over a webview
//! vanished for two refreshes when the webview went. A dropped surface is
//! retired instead: its view stays where it is, taking no input, until the
//! next frame of the window has drawn it transparent, for the same refresh as
//! the window's own layer, and that frame has been shown. A surface the
//! composition takes back in the meantime is revived as it is.

unsafe extern "C" {
    /// Host time in seconds, the clock of a display link's timestamps.
    fn CACurrentMediaTime() -> f64;
}

/// The host time now, in seconds.
pub(super) fn now() -> f64 {
    // SAFETY: a plain clock read.
    unsafe { CACurrentMediaTime() }
}

/// A frame a retired surface drew to show nothing.
pub(super) trait ShownFrame {
    /// Whether the frame has reached the screen.
    fn is_shown(&self) -> bool;
}

impl ShownFrame for crate::renderer::PresentedFrame {
    fn is_shown(&self) -> bool {
        crate::renderer::PresentedFrame::is_shown(self)
    }
}

/// How long (seconds) a retired surface waits for its transparent frame to be
/// shown once it is drawn. The system can skip a frame, which then never reads
/// as shown, and a window that left the screen shows none until it is back.
const SHOWN_TIMEOUT: f64 = 0.5;

/// The retired surfaces of a window, keyed by surface id `I`, each a surface
/// `S` whose transparent frame is an `F`.
pub(super) struct Retired<I, S, F> {
    surfaces: Vec<RetiredSurface<I, S, F>>,
}

struct RetiredSurface<I, S, F> {
    id: I,
    surface: S,
    cleared: Cleared<F>,
}

enum Cleared<F> {
    /// The transparent frame is still to be drawn.
    Pending,
    /// Drawn at host time `at`; `frame` is `None` when the renderer drew
    /// nothing.
    Drawn { at: f64, frame: Option<F> },
}

impl<I, S, F> Default for Retired<I, S, F> {
    fn default() -> Self {
        Self {
            surfaces: Vec::new(),
        }
    }
}

impl<I: Copy + Eq, S, F: ShownFrame> Retired<I, S, F> {
    /// Keeps `surface`, which the composition dropped, until it shows nothing.
    pub(super) fn retire(&mut self, id: I, surface: S) {
        self.surfaces.push(RetiredSurface {
            id,
            surface,
            cleared: Cleared::Pending,
        });
    }

    /// Takes back the surface `id`, if it is still retired, as it is.
    pub(super) fn revive(&mut self, id: I) -> Option<S> {
        let index = self.surfaces.iter().position(|retired| retired.id == id)?;
        Some(self.surfaces.remove(index).surface)
    }

    /// Whether a retired surface still waits for the window's next frame to
    /// draw it transparent.
    pub(super) fn awaits_frame(&self) -> bool {
        self.surfaces
            .iter()
            .any(|retired| matches!(retired.cleared, Cleared::Pending))
    }

    pub(super) fn is_empty(&self) -> bool {
        self.surfaces.is_empty()
    }

    /// Draws every retired surface that is still to show nothing transparent
    /// with `draw`, in a frame of the window drawn at host time `now`.
    pub(super) fn clear(&mut self, now: f64, mut draw: impl FnMut(&mut S) -> Option<F>) {
        for retired in &mut self.surfaces {
            if matches!(retired.cleared, Cleared::Pending) {
                let frame = draw(&mut retired.surface);
                retired.cleared = Cleared::Drawn { at: now, frame };
            }
        }
    }

    /// Lets go of the retired surfaces whose transparent frame is shown, or
    /// was drawn [`SHOWN_TIMEOUT`] before host time `now`, for their views to
    /// be removed.
    pub(super) fn release(&mut self, now: f64) -> Vec<S> {
        let mut released = Vec::new();
        let mut index = 0;
        while index < self.surfaces.len() {
            let done = match &self.surfaces[index].cleared {
                Cleared::Pending => false,
                Cleared::Drawn { at, frame } => {
                    frame.as_ref().is_some_and(ShownFrame::is_shown) || now - at >= SHOWN_TIMEOUT
                }
            };
            if done {
                released.push(self.surfaces.remove(index).surface);
            } else {
                index += 1;
            }
        }
        released
    }

    pub(super) fn surfaces_mut(&mut self) -> impl Iterator<Item = &mut S> {
        self.surfaces.iter_mut().map(|retired| &mut retired.surface)
    }
}

#[cfg(test)]
mod tests {
    //! The rule these check, from the flash a dialog over a webview made when
    //! the webview went: a GPUI surface the composition drops stays in the
    //! window until the window has drawn it transparent and that frame has
    //! been shown, or [`SHOWN_TIMEOUT`] has passed since it was drawn; a
    //! surface the composition takes back before then is the same surface
    //! and is not removed.

    use std::{cell::Cell, rc::Rc};

    use super::{Retired, SHOWN_TIMEOUT, ShownFrame};

    /// A transparent frame, shown once the compositor reaches it, as
    /// `presentedTime` turns non-zero.
    struct Frame(Rc<Cell<bool>>);

    impl ShownFrame for Frame {
        fn is_shown(&self) -> bool {
            self.0.get()
        }
    }

    /// A refresh at 60 Hz, in seconds.
    const REFRESH: f64 = 1. / 60.;

    #[test]
    fn a_cleared_frame_never_shown_holds_the_view_for_half_a_second() {
        let mut retired = Retired::<u32, &str, Frame>::default();
        retired.retire(1, "overlay");
        let drawn_at = 1000.;
        retired.clear(drawn_at, |_| Some(Frame(Rc::new(Cell::new(false)))));
        assert!(retired.release(drawn_at + 0.49).is_empty());
        assert_eq!(retired.release(drawn_at + 0.5), vec!["overlay"]);
    }

    #[test]
    fn a_dropped_surface_waits_for_its_cleared_frame_to_be_shown() {
        let mut retired = Retired::<u32, &str, Frame>::default();
        retired.retire(1, "overlay");
        // Nothing is drawn while the window is idle: the surface keeps what
        // it drew, however long that takes.
        assert!(retired.awaits_frame());
        assert!(retired.release(1000. + 10.).is_empty());
        let shown = Rc::new(Cell::new(false));
        retired.clear(1010., |_| Some(Frame(shown.clone())));
        assert!(!retired.awaits_frame());
        assert!(retired.release(1010. + 2. * REFRESH).is_empty());
        shown.set(true);
        assert_eq!(retired.release(1010. + 3. * REFRESH), vec!["overlay"]);
        assert!(retired.is_empty());
    }

    /// What happens to the two surfaces of a window, in any order.
    #[derive(Clone, Copy, Debug)]
    enum Event {
        /// The composition drops surface `0` or `1`.
        Drop(usize),
        /// The composition wants surface `0` or `1`: the retired one back, or
        /// a new one.
        Take(usize),
        /// The window draws a frame; the renderer gives a transparent frame
        /// back, or draws nothing.
        Draw { frame: bool },
        /// The compositor shows every frame drawn so far.
        Show,
        /// Time passes.
        Wait,
    }

    const EVENTS: [Event; 8] = [
        Event::Drop(0),
        Event::Drop(1),
        Event::Take(0),
        Event::Take(1),
        Event::Draw { frame: true },
        Event::Draw { frame: false },
        Event::Show,
        Event::Wait,
    ];

    /// Two waits cross [`SHOWN_TIMEOUT`], one does not.
    const WAIT: f64 = 0.3;

    /// Where a surface instance is, as the rule sees it.
    #[derive(Clone, Copy, PartialEq, Debug)]
    enum Place {
        InUse,
        /// Dropped; drawn transparent at a time, in a draw that presented a
        /// frame (its number) or nothing.
        Dropped {
            drawn: Option<(f64, Option<usize>)>,
        },
        Removed,
    }

    /// Every order of up to six events, applied to the real bookkeeping, with
    /// what may be removed worked out from the rule after every step, as the
    /// window releases after every frame.
    #[test]
    fn every_order_of_six_events_removes_only_what_the_rule_allows() {
        let mut cases = 0;
        let mut orders = vec![Vec::new()];
        while let Some(order) = orders.pop() {
            check_order(&order);
            cases += 1;
            if order.len() < 6 {
                for event in EVENTS {
                    let mut longer = order.clone();
                    longer.push(event);
                    orders.push(longer);
                }
            }
        }
        // 8^0 + 8^1 + ... + 8^6 orders.
        assert_eq!(cases, 299_593);
    }

    fn check_order(order: &[Event]) {
        let mut retired = Retired::<usize, usize, Frame>::default();
        // Surface instances, by number; ids 0 and 1 start in use.
        let mut places = vec![Place::InUse, Place::InUse];
        let mut current = [0, 1];
        // Whether each draw's frames are shown.
        let mut shown: Vec<Rc<Cell<bool>>> = Vec::new();
        let mut now = 1000.;
        for (step, event) in order.iter().enumerate() {
            match *event {
                Event::Drop(id) => {
                    if places[current[id]] == Place::InUse {
                        places[current[id]] = Place::Dropped { drawn: None };
                        retired.retire(id, current[id]);
                    }
                }
                Event::Take(id) => match places[current[id]] {
                    Place::InUse => {}
                    Place::Dropped { .. } => {
                        assert_eq!(retired.revive(id), Some(current[id]), "{order:?} {step}");
                        places[current[id]] = Place::InUse;
                    }
                    Place::Removed => {
                        assert_eq!(retired.revive(id), None, "{order:?} {step}");
                        current[id] = places.len();
                        places.push(Place::InUse);
                    }
                },
                Event::Draw { frame } => {
                    // The frames one draw presents are shown together.
                    let draw = shown.len();
                    shown.push(Rc::new(Cell::new(false)));
                    retired.clear(now, |_| frame.then(|| Frame(shown[draw].clone())));
                    for place in &mut places {
                        if let Place::Dropped {
                            drawn: drawn @ None,
                        } = place
                        {
                            *drawn = Some((now, frame.then_some(draw)));
                        }
                    }
                }
                Event::Show => shown.iter().for_each(|frame| frame.set(true)),
                Event::Wait => now += WAIT,
            }

            let expected_awaits = places
                .iter()
                .any(|place| *place == Place::Dropped { drawn: None });
            assert_eq!(retired.awaits_frame(), expected_awaits, "{order:?} {step}");

            let mut expected = Vec::new();
            for (instance, place) in places.iter_mut().enumerate() {
                if let Place::Dropped {
                    drawn: Some((at, frame)),
                } = *place
                    && (frame.is_some_and(|frame| shown[frame].get()) || now - at >= SHOWN_TIMEOUT)
                {
                    expected.push(instance);
                    *place = Place::Removed;
                }
            }
            let mut released = retired.release(now);
            released.sort();
            assert_eq!(released, expected, "{order:?} {step}");
            assert_eq!(
                retired.is_empty(),
                !places
                    .iter()
                    .any(|place| matches!(place, Place::Dropped { .. })),
                "{order:?} {step}"
            );
        }
    }
}
