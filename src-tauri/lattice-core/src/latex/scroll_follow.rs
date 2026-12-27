//! The rules two panes that scroll each other keep, apart from any window:
//! which pane leads ([`Follow`]), where a line edited since the compile sat in
//! the compiled text ([`Carry`]), and how a PDF's sheet lines up with its
//! pages read one after another ([`Sheet`]).

use std::time::{Duration, Instant};

mod carry;
mod glide;
mod sheet;

pub use carry::{Carry, Edit};
pub use glide::{Glide, GLIDE};
pub use sheet::{Sheet, SheetRow};

/// How long after the reader's hand was last on a pane its scrolls are still
/// the hand's: one that a key or a wheel asks for lands a frame or so later.
pub const HAND_HOLDS: Duration = Duration::from_millis(160);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pane {
    /// One source editor among those open.
    Source(u64),
    Pdf,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hand {
    /// A wheel, a trackpad or a drag of the scrollbar.
    Pointer,
    /// A key that moves through the text.
    Key,
}

/// What a pane says happened to it.
#[derive(Clone, Copy, Debug)]
pub enum Report {
    /// Input of the reader's that scrolls it arrived.
    Hand(Hand, Instant),
    /// Everything the input of that instant does has been done. Said by the
    /// pane, which knows its frames: a key that moved nothing, or a wheel at
    /// the end of the text, must not lend its hand to the next scroll.
    Lapsed(Instant),
    /// The program scrolled it: a jump, a search, a rebuild, a restored
    /// place, the following itself.
    Wrote,
    /// A click, which may jump.
    Press,
    /// It is somewhere else now, `autoscroll` when it moved to keep a caret
    /// in view.
    Scrolled { autoscroll: bool, at: Instant },
}

/// Where a pane was when its moves were last accounted for. Asked before the
/// reader's input it takes in what the program did, so that asked again after
/// it, only what the input itself moved is the hand's.
#[derive(Debug, Default)]
pub struct Place(f64);

impl Place {
    /// Whether the pane is elsewhere than when last asked.
    pub fn moved(&mut self, now: f64) -> bool {
        let moved = (now - self.0).abs() > 0.5;
        if moved {
            self.0 = now;
        }
        moved
    }

    /// The reader's input is about to scroll the pane, now at `now`.
    pub fn before_input(&mut self, now: f64) {
        self.moved(now);
    }

    /// What to say once the input has left the pane at `now`: nothing when it
    /// moved nothing, as a wheel over the margin or at the end does.
    pub fn input(&mut self, hand: Hand, now: f64, at: Instant) -> Option<[Report; 3]> {
        let scrolled = Report::Scrolled { autoscroll: false, at };
        self.moved(now).then_some([Report::Hand(hand, at), scrolled, Report::Lapsed(at)])
    }
}

/// Which pane leads. Only a scroll of the reader's hand makes one lead.
#[derive(Debug, Default)]
pub struct Follow {
    touched: Option<(Pane, Hand, Instant)>,
}

impl Follow {
    /// Take in what `pane` says. True when the other pane is to follow it.
    pub fn hear(&mut self, pane: Pane, report: Report) -> bool {
        match report {
            // The pane under the hand takes the lead at once.
            Report::Hand(hand, at) => self.touched = Some((pane, hand, at)),
            Report::Lapsed(of) => {
                self.touched.take_if(|(on, _, at)| *on == pane && *at == of);
            }
            Report::Wrote => {
                self.touched.take_if(|(on, ..)| *on == pane);
            }
            Report::Press => self.touched = None,
            Report::Scrolled { autoscroll, at } => {
                return self.touched.is_some_and(|(on, hand, when)| {
                    on == pane
                        && at.saturating_duration_since(when) <= HAND_HOLDS
                        // A caret only scrolls the source by hand when a key
                        // moved it.
                        && (!autoscroll || hand == Hand::Key)
                });
            }
        }
        false
    }
}

#[cfg(test)]
mod tests;
