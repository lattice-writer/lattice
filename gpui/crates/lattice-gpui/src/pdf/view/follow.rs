//! The viewer's half of scrolling a source and its PDF together
//! (`shell/scroll_sync.rs` is the other): what happens to it, said as
//! [`Report`]s, the place in the middle of the view, and moving there.
//!
//! Only a viewer whose host offers it ([`PdfView::offer_sync`]) says
//! anything, so the separate window and a root document's tab have neither the
//! button nor the following.

use std::{path::Path, time::Instant};

use gpui::{DispatchPhase, MouseDownEvent, WeakEntity};
use lattice_core::latex::scroll_follow::{Glide, Hand, Report, Sheet, SheetRow};

use super::*;

/// Points between one page and the next in the reading order the table is
/// asked in. Any one value serves, as long as both lookups get it.
const PAGE_BREAK: f64 = 10.;

/// What the viewer tells its host about the following.
pub enum FollowEvent {
    Said(Report),
    /// The toolbar's Sync scrolling was pressed.
    Toggle,
    /// Other bytes are on screen.
    Shown,
}

#[derive(Default)]
pub(in crate::pdf) struct Following {
    /// The Sync scrolling control: `None` where no host offers it, else
    /// whether it is on and whether there is a table to scroll by.
    offered: Option<(bool, bool)>,
    /// The digest last said [`FollowEvent::Shown`] of, which may be none.
    shown: Option<Option<String>>,
    /// What the place was last worked out from: a frame that moved and laid
    /// out nothing has nothing to say.
    seen: Option<((f32, f32), f32, usize, usize)>,
    /// The reading offset last in the middle of the view.
    position: f64,
    /// A long step under way, and the offset it last left the view at.
    glide: Option<(Glide, (f32, f32))>,
    /// The reader's input whose effects the next frame shows.
    hand: Option<Instant>,
}

impl Following {
    /// Another document, or none.
    pub(super) fn reset(&mut self) {
        (self.shown, self.seen, self.glide) = (None, None, None);
    }
}

impl PdfView {
    pub(in crate::pdf) fn sync_control(&self) -> Option<(bool, bool)> {
        self.following.offered
    }

    pub fn offer_sync(&mut self, offered: Option<(bool, bool)>, cx: &mut Context<Self>) {
        if self.following.offered != offered {
            self.following.offered = offered;
            self.following.seen = None;
            if offered != Some((true, true)) {
                self.following.glide = None;
            }
            cx.notify();
        }
    }

    /// The file on screen and the digest of the bytes shown.
    pub fn shown(&self) -> Option<(&Path, &str)> {
        self.document.as_ref()?;
        self.source.as_deref().zip(self.shown_digest.as_deref())
    }

    /// Leave the view where it is: what it was gliding to no longer holds.
    pub fn stop_following(&mut self) {
        self.following.glide = None;
    }

    /// Where each page's top is in reading order, then where the last ends,
    /// in PDF points (`ScrollMap`'s `edges`).
    pub fn page_edges(&self) -> Vec<f64> {
        let mut edges = vec![0.];
        let count = self.page_sizes().len();
        for (ix, (_, height)) in self.page_sizes().iter().enumerate() {
            let end = edges[ix] + f64::from(*height);
            edges.push(if ix + 1 < count {
                end + PAGE_BREAK
            } else {
                end
            });
        }
        edges
    }

    /// The sheet as laid out, against the reading order.
    fn reading_sheet(&self, edges: &[f64]) -> Sheet {
        let mut rows: Vec<(usize, usize, f64, f64)> = Vec::new();
        for ix in 0..self.layout.len() {
            let Some(page) = self.layout.page(ix) else {
                continue;
            };
            let (top, bottom) = (f64::from(page.y), f64::from(page.bottom()));
            match rows.last_mut() {
                // Side by side: the same row, read left then right.
                Some(row) if row.2 == top => (row.1, row.3) = (ix, row.3.max(bottom)),
                _ => rows.push((ix, ix, top, bottom)),
            }
        }
        let mut segments = Vec::new();
        for (at, &(first, last, top, bottom)) in rows.iter().enumerate() {
            let Some(&(_, height)) = self.page_sizes().get(last) else {
                continue;
            };
            let end = edges[last] + f64::from(height);
            segments.push(SheetRow {
                read: (edges[first], end),
                sheet: (top, bottom),
            });
            if let Some(&(next, _, next_top, _)) = rows.get(at + 1) {
                segments.push(SheetRow {
                    read: (end, edges[next]),
                    sheet: (bottom, next_top),
                });
            }
        }
        Sheet(segments)
    }

    fn reading_middle(&self, edges: &[f64]) -> Option<f64> {
        let height = self.viewport_size().1;
        if height <= 0. || self.drawing.hidden {
            return None;
        }
        let middle = f64::from(self.scroll_offset().1 + height / 2.);
        self.reading_sheet(edges).read_at(middle)
    }

    /// The page (1-based) and PDF points down it in the middle of the view,
    /// with the edges they were measured against.
    pub fn middle_place(&self) -> Option<(u32, f64, Vec<f64>)> {
        let edges = self.page_edges();
        let read = self.reading_middle(&edges)?;
        let pages = self.page_sizes().len();
        let page = edges[..pages].partition_point(|top| *top <= read).max(1);
        Some((page as u32, read - edges[page - 1], edges))
    }

    /// Put page `page` (1-based), `y` points down, in the middle of the view.
    pub fn follow_to(&mut self, page: u32, y: f64, cx: &mut Context<Self>) {
        let edges = self.page_edges();
        let height = self.viewport_size().1;
        let Some(ix) = (page as usize).checked_sub(1) else {
            return;
        };
        if ix >= self.page_sizes().len() || height <= 0. || self.drawing.hidden {
            return;
        }
        self.tell_follow(FollowEvent::Said(Report::Wrote), cx);
        // The book lays out one spread: lay out the one the place is on.
        if self.page_mode == PageMode::Spread && self.layout.page(ix).is_none() {
            self.current_page = ix;
            self.relayout();
        }
        let Some(middle) = self.reading_sheet(&edges).height_of(edges[ix] + y) else {
            return;
        };
        let (x, from) = self.scroll_offset();
        let max = self.layout.max_scroll(self.viewport_size()).1.max(0.);
        let to = (middle as f32 - height / 2.).clamp(0., max);
        let glide = Glide::new(
            f64::from(from),
            f64::from(to),
            f64::from(height),
            cx.reduce_motion(),
            Instant::now(),
        );
        self.following.glide = glide.map(|glide| (glide, (x, from)));
        if glide.is_none() {
            self.set_scroll((x, to), cx);
        }
        cx.notify();
    }

    /// The reader's input has just scrolled the pages, or is about to.
    pub(in crate::pdf) fn hand(&mut self, hand: Hand, cx: &mut Context<Self>) {
        let at = Instant::now();
        self.following.glide = None;
        self.following.hand = Some(at);
        self.tell_follow(FollowEvent::Said(Report::Hand(hand, at)), cx);
        // The frame that shows what it did ends it.
        cx.notify();
    }

    pub(in crate::pdf) fn tell_follow(&self, event: FollowEvent, cx: &mut Context<Self>) {
        if self.following.offered.is_some() {
            cx.emit(PdfViewEvent::Follow(event));
        }
    }

    /// Each frame: step a glide, say where the view has moved to, and end the
    /// input that moved it.
    pub(in crate::pdf) fn follow_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((on, _)) = self.following.offered else {
            return;
        };
        if self.loading || self.pending_scroll.is_some() {
            self.following.glide = None;
            return;
        }
        let shown = self.document.as_ref().and(self.shown_digest.as_ref());
        if self.following.shown.as_ref().map(Option::as_ref) != Some(shown) {
            self.following.shown = Some(shown.cloned());
            self.tell_follow(FollowEvent::Shown, cx);
        }
        if let Some((glide, left)) = self.following.glide.take()
            // Someone else has moved the view since: theirs stands.
            && self.scroll_offset() == left
        {
            let (to, done) = glide.at(Instant::now());
            self.set_scroll((left.0, to as f32), cx);
            if !done {
                self.following.glide = Some((glide, self.scroll_offset()));
                window.request_animation_frame();
            }
        }
        let seen = (
            self.scroll_offset(),
            self.layout.scale,
            self.layout.len(),
            self.current_page,
        );
        if on && self.following.seen != Some(seen) {
            self.following.seen = Some(seen);
            let edges = self.page_edges();
            if let Some(position) = self.reading_middle(&edges)
                && (position - self.following.position).abs() > 0.5
            {
                self.following.position = position;
                let scrolled = Report::Scrolled {
                    autoscroll: false,
                    at: Instant::now(),
                };
                self.tell_follow(FollowEvent::Said(scrolled), cx);
            }
        }
        if let Some(at) = self.following.hand.take() {
            self.tell_follow(FollowEvent::Said(Report::Lapsed(at)), cx);
        }
    }
}

/// A press over the pages' area is no scroll: it may jump. The scrollbar says
/// itself when its press or drag moves the pages.
pub(in crate::pdf) fn hear_the_pointer(
    view: WeakEntity<PdfView>,
    area: Bounds<Pixels>,
    window: &mut Window,
) {
    window.on_mouse_event(move |event: &MouseDownEvent, phase, _, cx| {
        if phase == DispatchPhase::Capture && area.contains(&event.position) {
            view.update(cx, |this, cx| {
                this.following.glide = None;
                this.tell_follow(FollowEvent::Said(Report::Press), cx);
            })
            .ok();
        }
    });
}
