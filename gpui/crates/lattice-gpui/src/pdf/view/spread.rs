//! The two-page modes' control of a viewer: which layout the pages use, the
//! wheel and the keys that turn a book's spread, and the status the toolbar
//! reads.

use gpui::{Context, ScrollDelta, ScrollEvent};

use super::*;

/// Wheel travel that turns the book one spread, and a line's worth of it.
const BOOK_WHEEL_STEP: f32 = 60.;
const BOOK_WHEEL_LINE: f32 = 16.;

impl PdfView {
    /// The pages' layout: one a row, or the book's spreads.
    pub fn page_mode(&self) -> PageMode {
        self.page_mode
    }

    /// Show one page a row, the book's spreads, or the spreads in one
    /// continuous column. One choice for the app, kept across windows and
    /// runs (`preferences.rs`), like the zoom and the fit.
    pub fn set_page_mode(&mut self, mode: PageMode, cx: &mut Context<Self>) {
        if mode == self.page_mode {
            return;
        }
        self.page_mode = mode;
        self.book_wheel = 0.;
        preferences::update(|preferences| preferences.page_mode = mode);
        let scroll = self.scroll_offset();
        self.relayout();
        // A new layout puts the page in view somewhere else; the place is
        // kept rather than the offset, as a window resize keeps it.
        self.set_scroll(scroll, cx);
        if let Some(page) = self.layout.page(self.current_page) {
            let (_, scroll_y) = self.scroll_offset();
            let height = f32::from(self.viewport.size.height);
            if height > 0. && (page.y < scroll_y || page.y + page.h > scroll_y + height) {
                self.go_to_page(self.current_page, cx);
            }
        }
        self.sync_pages_soon(cx);
        self.settle(REFIT_SETTLE, cx);
        cx.notify();
    }

    /// A wheel turn in the book (`PageMode::Spread`): gathered until it is a
    /// spread's worth of travel, then the next or the previous one. `true`
    /// when the book took the turn, so the pages do not also scroll.
    pub(in crate::pdf) fn book_wheel(
        &mut self,
        event: &ScrollEvent,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.page_mode != PageMode::Spread {
            return false;
        }
        let delta = match event.delta {
            ScrollDelta::Pixels(delta) => f32::from(delta.y),
            ScrollDelta::Lines(lines) => lines.y * BOOK_WHEEL_LINE,
        };
        // Sideways only (a Shift-wheel or a trackpad pan) is the pages'
        // own scroll; a spread taller than the view scrolls towards its end
        // before it turns.
        if delta == 0. || self.book_can_scroll(delta > 0.) {
            return false;
        }
        self.book_wheel += delta;
        if self.book_wheel.abs() >= BOOK_WHEEL_STEP {
            let direction = if self.book_wheel > 0. { 1. } else { -1. };
            self.book_wheel = 0.;
            self.step_page(direction as isize, cx);
        }
        true
    }

    /// Whether the book's sheet can still scroll down (`down`) or up within
    /// the spread it shows, so the wheel and the keys move the page first.
    fn book_can_scroll(&self, down: bool) -> bool {
        let (_, max_y) = self.layout.max_scroll(self.viewport_size());
        let (_, y) = self.scroll_offset();
        if down { y < max_y - 0.5 } else { y > 0.5 }
    }

    /// A key that scrolls the pages, in the book: the same turn as a wheel,
    /// a spread at a time.
    pub(in crate::pdf) fn book_key(
        &mut self,
        key: &str,
        shifted: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.page_mode != PageMode::Spread {
            return false;
        }
        // A spread that overflows the view scrolls with the keys as one page
        // does, and turns once it has reached its end.
        let (down, up) = (
            matches!(key, "down" | "right" | "pagedown") || (key == "space" && !shifted),
            matches!(key, "up" | "left" | "pageup") || (key == "space" && shifted),
        );
        if (down && self.book_can_scroll(true)) || (up && self.book_can_scroll(false)) {
            return false;
        }
        let delta = match key {
            "down" | "right" | "pagedown" => 1,
            "space" if !shifted => 1,
            "up" | "left" | "pageup" => -1,
            "space" if shifted => -1,
            "home" => {
                self.go_to_page(0, cx);
                return true;
            }
            "end" => {
                let last = self.pages.len().saturating_sub(1);
                self.go_to_page(last, cx);
                return true;
            }
            _ => return false,
        };
        self.step_page(delta, cx);
        true
    }
}
