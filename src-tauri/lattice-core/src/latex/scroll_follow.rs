//! The rules two panes that scroll each other keep, apart from any window:
//! which pane leads ([`Follow`]), where a line edited since the compile sat in
//! the compiled text ([`Carry`]), and how a PDF's sheet lines up with its
//! pages read one after another ([`Sheet`]).

use std::time::{Duration, Instant};

mod carry;
mod sheet;

pub use carry::Carry;
pub use sheet::{Sheet, SheetRow};

/// How long after the reader's hand was last on a pane its scrolls are still
/// the hand's: one that a key or a wheel asks for lands a frame or so later.
pub const HAND_HOLDS: Duration = Duration::from_millis(160);

/// Positions closer than this are the same one.
const SAME: f64 = 0.01;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pane {
    Source,
    Pdf,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hand {
    /// A wheel, a trackpad or a drag of the scrollbar.
    Pointer,
    /// A key that moves through the text.
    Key,
}

/// Which pane leads. Only the reader's hand makes one lead: a jump, a search,
/// a rebuild, a restored place and the following itself touch nothing.
#[derive(Debug, Default)]
pub struct Follow {
    touched: Option<(Pane, Hand, Instant)>,
    /// Where each pane was last put by the following, until it reports
    /// somewhere else.
    written: [Option<f64>; 2],
}

impl Follow {
    /// The reader's hand is on `pane`, which takes the lead at once.
    pub fn touch(&mut self, pane: Pane, hand: Hand, at: Instant) {
        self.touched = Some((pane, hand, at));
    }

    /// The following moved `pane` to `position`.
    pub fn wrote(&mut self, pane: Pane, position: f64) {
        self.written[pane as usize] = Some(position);
    }

    /// `pane` scrolled to `position`; `autoscroll` when it moved to keep a
    /// caret in view. Whether the other pane is to follow it.
    pub fn scrolled(&mut self, pane: Pane, position: f64, autoscroll: bool, at: Instant) -> bool {
        let written = &mut self.written[pane as usize];
        if written.is_some_and(|written| (written - position).abs() < SAME) {
            return false;
        }
        *written = None;
        self.touched.is_some_and(|(touched, hand, when)| {
            touched == pane
                && at.saturating_duration_since(when) <= HAND_HOLDS
                // A caret only scrolls the source by hand when a key moved it.
                && (!autoscroll || hand == Hand::Key)
        })
    }
}

#[cfg(test)]
mod tests;
