//! How a following pane gets to its place.

use std::time::{Duration, Instant};

/// A long step is eased over this.
pub const GLIDE: Duration = Duration::from_millis(70);

/// A step eased rather than jumped: a short one reads as scrolling already,
/// a long one (more than an eighth of the view) would read as a cut.
#[derive(Clone, Copy, Debug)]
pub struct Glide {
    from: f64,
    to: f64,
    started: Instant,
}

impl Glide {
    /// `None` when the pane is to be put at `to` at once.
    pub fn new(
        from: f64, to: f64, viewport: f64, reduce_motion: bool, at: Instant,
    ) -> Option<Self> {
        let long = (to - from).abs() > viewport / 8.0;
        (long && !reduce_motion).then_some(Self { from, to, started: at })
    }

    /// Where the pane is at `now`, and whether it has arrived.
    pub fn at(&self, now: Instant) -> (f64, bool) {
        let done = now.saturating_duration_since(self.started).as_secs_f64() / GLIDE.as_secs_f64();
        if done >= 1.0 {
            return (self.to, true);
        }
        // Eased out: fast away, settling into place.
        (self.from + (self.to - self.from) * (1.0 - (1.0 - done) * (1.0 - done)), false)
    }
}
