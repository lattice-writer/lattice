//! The viewer's half of scrolling a source and its PDF together
//! (`shell/scroll_sync.rs` is the other): which of its scrolls are the
//! reader's own, the place in the middle of the view, and moving there.
//!
//! Only a viewer whose host offers it ([`PdfView::offer_sync`]) says
//! anything, so the separate window and a root document's tab have neither the
//! button nor the following.

use std::time::Instant;

use gpui::{DispatchPhase, MouseDownEvent, MouseMoveEvent, MouseUpEvent, WeakEntity};
use lattice_core::latex::scroll_follow::{Glide, Hand, Sheet, SheetRow};

use super::*;

/// Points between one page and the next in the reading order the table is
/// asked in. Any one value serves, as long as both lookups get it.
const PAGE_BREAK: f64 = 10.;
/// The scrollbar's track at the area's right edge (`lattice_ui::scrollbar`).
const TRACK: f32 = 10.;

/// What the viewer tells its host about the following.
pub enum FollowEvent {
    /// The reader's hand scrolled the pages.
    Hand(Hand, Instant),
    /// A click on the pages: no scroll of the hand's.
    Press,
    /// Another place is in the middle of the view.
    Scrolled(Instant),
    /// The toolbar's Sync scrolling was pressed.
    Toggle,
    /// Other bytes are on screen.
    Shown,
}

#[derive(Default)]
pub(in crate::pdf) struct Following {
    /// The Sync scrolling control: `None` where no host offers it, else
    /// whether it is on and whether there is a table to scroll by.
    pub(in crate::pdf) offered: Option<(bool, bool)>,
    shown: Option<String>,
    /// The reading offset last in the middle of the view.
    position: f64,
    glide: Option<Glide>,
    /// The scrollbar is held.
    bar_held: bool,
}

impl PdfView {
    pub(in crate::pdf) fn sync_control(&self) -> Option<(bool, bool)> {
        self.following.offered
    }

    pub fn offer_sync(&mut self, offered: Option<(bool, bool)>, cx: &mut Context<Self>) {
        if self.following.offered != offered {
            self.following.offered = offered;
            cx.notify();
        }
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
        self.following.glide = Glide::new(
            f64::from(from),
            f64::from(to),
            f64::from(height),
            cx.reduce_motion(),
            Instant::now(),
        );
        if self.following.glide.is_none() {
            self.set_scroll((x, to), cx);
        }
        cx.notify();
    }

    pub(in crate::pdf) fn hand(&mut self, hand: Hand, cx: &mut Context<Self>) {
        self.following.glide = None;
        self.tell_follow(FollowEvent::Hand(hand, Instant::now()), cx);
    }

    pub(in crate::pdf) fn tell_follow(&self, event: FollowEvent, cx: &mut Context<Self>) {
        if self.following.offered.is_some() {
            cx.emit(PdfViewEvent::Follow(event));
        }
    }

    /// Each frame: step a glide, and say where the view has moved to.
    pub(in crate::pdf) fn follow_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.following.offered.is_none() || self.loading || self.pending_scroll.is_some() {
            return;
        }
        if self.document.is_some() && self.following.shown != self.shown_digest {
            self.following.shown = self.shown_digest.clone();
            self.tell_follow(FollowEvent::Shown, cx);
        }
        if let Some(glide) = self.following.glide {
            let (to, done) = glide.at(Instant::now());
            let (x, _) = self.scroll_offset();
            self.set_scroll((x, to as f32), cx);
            if done {
                self.following.glide = None;
            } else {
                window.request_animation_frame();
            }
        }
        let edges = self.page_edges();
        if let Some(position) = self.reading_middle(&edges)
            && (position - self.following.position).abs() > 0.5
        {
            self.following.position = position;
            self.tell_follow(FollowEvent::Scrolled(Instant::now()), cx);
        }
    }
}

/// Presses and drags over the pages' area: a drag of the scrollbar, which
/// starts on its track `inset` from the area's right edge, is the hand's
/// scroll; any other press is only a press.
pub(in crate::pdf) fn hear_the_pointer(
    view: WeakEntity<PdfView>,
    area: Bounds<Pixels>,
    window: &mut Window,
) {
    let down = view.clone();
    window.on_mouse_event(move |event: &MouseDownEvent, phase, _, cx| {
        if phase != DispatchPhase::Capture || !area.contains(&event.position) {
            return;
        }
        down.update(cx, |this, cx| {
            let edge = area.right() - px(this.column_inset());
            let on_track = event.button == MouseButton::Left
                && event.position.x <= edge
                && event.position.x >= edge - px(TRACK);
            this.following.bar_held = on_track;
            if on_track {
                this.hand(Hand::Pointer, cx);
            } else {
                this.tell_follow(FollowEvent::Press, cx);
            }
        })
        .ok();
    });
    let dragged = view.clone();
    window.on_mouse_event(move |_: &MouseMoveEvent, phase, _, cx| {
        if phase == DispatchPhase::Capture {
            dragged
                .update(cx, |this, cx| {
                    if this.following.bar_held {
                        this.hand(Hand::Pointer, cx);
                    }
                })
                .ok();
        }
    });
    window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
        if phase == DispatchPhase::Capture {
            view.update(cx, |this, _| this.following.bar_held = false)
                .ok();
        }
    });
}
