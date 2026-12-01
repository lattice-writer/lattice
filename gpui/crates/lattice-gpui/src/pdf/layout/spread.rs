//! Two pages side by side: the spine that pairs the pages, the scale that
//! fits a spread, and the two layouts a two-page mode uses — every spread in
//! one scrolling column, or one spread centred in the view.
//!
//! The pages pair as an open book does: page 1 alone, then 2-3, 4-5, and a
//! last page left without a partner centred on its own row. Each page keeps
//! a box of its own on the sheet, so everything drawn over a page (search
//! hits, the selection, links, note pins, the live preview) works in a
//! spread as it does in the column.

use std::ops::Range;

use super::{FitMode, Layout, PAGE_GAP, Rect, clamp_scale};

/// Between the two pages of a spread, as wide as the gap under a page.
pub const SPREAD_GAP: f32 = 10.;

/// How the pages are laid out: today's single column, an open book's spreads
/// one at a time, or every spread in one continuous column.
///
/// One choice for the app, not the project, like the zoom and the fit
/// (`preferences.rs`), so a wide screen or the PDF's own window reads two
/// pages at once everywhere.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum PageMode {
    /// One page per row (the viewer's own layout).
    #[default]
    Single,
    /// Spreads one at a time: the sheet is the spread in view, centred.
    Spread,
    /// Every spread, one under another, in one scrolling column.
    SpreadContinuous,
}

impl PageMode {
    /// Whether the pages are paired in spreads.
    pub fn spreads(self) -> bool {
        self != PageMode::Single
    }
}

/// The spread (row) a 0-based page is on: page 1 alone, then 2-3, 4-5, …
pub fn spread_of(page: usize) -> usize {
    page.div_ceil(2)
}

/// The first page (0-based) of a spread, in any document.
pub fn spread_start(spread: usize) -> usize {
    if spread == 0 { 0 } else { 2 * spread - 1 }
}

/// The pages of a spread, of `count` pages: two, or one for page 1 and for a
/// last page left without a partner.
pub fn spread_pages(spread: usize, count: usize) -> Range<usize> {
    let start = spread_start(spread).min(count);
    // Page 1 stands alone, the cover's verso blank.
    let end = if spread == 0 { start + 1 } else { start + 2 };
    start..end.min(count)
}

/// How many spreads `count` pages make: page 1 alone, then pairs.
pub fn spread_count(count: usize) -> usize {
    if count == 0 {
        0
    } else {
        spread_of(count - 1) + 1
    }
}

/// The scale that fits a spread (its pages side by side) into `viewport`:
/// the same rule as [`super::fit_scale`], with the gap between the pages
/// taken out of the width, so Fit width in a two-page mode fits the pair
/// rather than each page.
pub fn fit_spread_scale(
    mode: FitMode,
    page_sizes: &[(f32, f32)],
    spread: &Range<usize>,
    viewport: (f32, f32),
) -> f32 {
    let (width_pt, height_pt) = spread_points(page_sizes, spread);
    let gap = if spread.len() > 1 { SPREAD_GAP } else { 0. };
    let width = (viewport.0.max(1.) - gap).max(1.) / width_pt.max(1.);
    let scale = match mode {
        FitMode::Width => width,
        FitMode::Height => width.min(viewport.1.max(1.) / height_pt.max(1.)),
    };
    clamp_scale(scale)
}

/// One row of the sheet: a page of the single column, or a spread's pages
/// side by side.
#[derive(Clone, Debug)]
pub(super) struct Row {
    pub(super) pages: Range<usize>,
    pub(super) y: f32,
    pub(super) h: f32,
}

impl Row {
    pub(super) fn bottom(&self) -> f32 {
        self.y + self.h
    }
}

impl Layout {
    /// Every spread in one scrolling column, as the single column stacks its
    /// pages.
    pub fn continuous(page_sizes: &[(f32, f32)], scale: f32, viewport_width: f32) -> Self {
        let count = page_sizes.len();
        let spreads: Vec<_> = (0..spread_count(count))
            .map(|spread| spread_pages(spread, count))
            .collect();
        let width = spreads
            .iter()
            .map(|pages| spread_width(page_sizes, pages, scale))
            .fold(viewport_width, f32::max);
        Self::stack(page_sizes, scale, spreads, width, 0., 0.)
    }

    /// One spread, centred in a viewport `viewport` tall: the book's page.
    /// An empty document lays out nothing.
    pub fn spread(
        page_sizes: &[(f32, f32)],
        scale: f32,
        viewport: (f32, f32),
        page: usize,
    ) -> Self {
        let count = page_sizes.len();
        if count == 0 {
            return Self::default();
        }
        let pages = spread_pages(spread_of(page.min(count - 1)), count);
        let width = viewport.0.max(spread_width(page_sizes, &pages, scale));
        let top = ((viewport.1 - spread_height(page_sizes, &pages, scale)) / 2.).max(0.);
        Self::stack(
            page_sizes,
            scale,
            vec![pages],
            width,
            top,
            viewport.1.max(0.),
        )
    }

    /// Lay out `spreads` one under another from `top`, each centred in a
    /// sheet `width` across, and no shorter than `height` (a book's viewport).
    fn stack(
        page_sizes: &[(f32, f32)],
        scale: f32,
        spreads: Vec<Range<usize>>,
        width: f32,
        top: f32,
        height: f32,
    ) -> Self {
        let first = spreads.first().map_or(0, |pages| pages.start);
        let count = spreads.len();
        let mut pages = Vec::new();
        let mut rows = Vec::with_capacity(count);
        let mut y = top;
        for (ix, spread) in spreads.iter().enumerate() {
            let (w, h) = spread_size(page_sizes, spread, scale);
            let mut x = ((width - w) / 2.).max(0.);
            for page in spread.clone() {
                let (page_width, page_height) = page_sizes[page];
                pages.push(Rect {
                    x,
                    y,
                    w: page_width * scale,
                    h: page_height * scale,
                });
                x += page_width * scale + SPREAD_GAP;
            }
            rows.push(Row {
                pages: spread.clone(),
                y,
                h,
            });
            y += h + if ix + 1 < count { PAGE_GAP } else { 0. };
        }
        Layout::from_rows(
            scale,
            pages,
            rows,
            first,
            page_sizes.len(),
            width,
            y.max(height),
        )
    }
}

/// A spread's size on the sheet at `scale`.
fn spread_size(page_sizes: &[(f32, f32)], spread: &Range<usize>, scale: f32) -> (f32, f32) {
    let (width_pt, height_pt) = spread_points(page_sizes, spread);
    let gap = if spread.len() > 1 { SPREAD_GAP } else { 0. };
    (width_pt * scale + gap, height_pt * scale)
}

/// A spread's width on the sheet at `scale`.
fn spread_width(page_sizes: &[(f32, f32)], spread: &Range<usize>, scale: f32) -> f32 {
    spread_size(page_sizes, spread, scale).0
}

/// A spread's height on the sheet at `scale`.
fn spread_height(page_sizes: &[(f32, f32)], spread: &Range<usize>, scale: f32) -> f32 {
    spread_size(page_sizes, spread, scale).1
}

/// A spread's pages' sizes added up: across, and the tallest.
fn spread_points(page_sizes: &[(f32, f32)], spread: &Range<usize>) -> (f32, f32) {
    let pages = spread.clone().filter(|page| *page < page_sizes.len());
    let width = pages.clone().map(|page| page_sizes[page].0).sum();
    let height = pages.map(|page| page_sizes[page].1).fold(0., f32::max);
    (width, height)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LETTER: (f32, f32) = (612., 792.);

    /// The spine: page 1 alone, then 2-3, 4-5, and the pages of a document
    /// that ends on an odd count left with a last spread of one.
    #[test]
    fn spreads_pair_the_pages_as_a_book_opens() {
        assert_eq!(spread_of(0), 0);
        assert_eq!(spread_of(1), 1);
        assert_eq!(spread_of(2), 1);
        assert_eq!(spread_of(3), 2);
        assert_eq!(spread_of(6), 3);
        assert_eq!(spread_start(0), 0);
        assert_eq!(spread_start(1), 1);
        assert_eq!(spread_start(4), 7);
        // Pages 2 and 3 are the first pair; page 1 is spread 0 on its own.
        assert_eq!(spread_pages(0, 12), 0..1);
        assert_eq!(spread_pages(1, 12), 1..3);
        assert_eq!(spread_pages(5, 12), 9..11);
        // Seven spreads for twelve pages: page 12 is alone in the last.
        assert_eq!(spread_count(12), 7);
        assert_eq!(spread_pages(6, 12), 11..12);
        assert_eq!(spread_count(3), 2);
        assert_eq!(spread_count(1), 1);
        assert_eq!(spread_count(0), 0);
        assert_eq!(spread_pages(0, 0), 0..0);
        every_page_is_on_one_spread(12);
    }

    /// Every page from 1 to 40 is on exactly one spread, in order, and the
    /// spreads hold one page or two and never a gap.
    fn every_page_is_on_one_spread(count: usize) {
        let mut seen = Vec::new();
        for spread in 0..spread_count(count) {
            let pages = spread_pages(spread, count);
            assert!(!pages.is_empty(), "spread {spread} of {count}");
            assert!(pages.len() <= 2);
            seen.extend(pages);
        }
        assert_eq!(seen, (0..count).collect::<Vec<_>>());
    }

    /// Two pages of a spread sit side by side on one row, a lone page centred
    /// on its row, and Fit width fits the pair rather than one page.
    #[test]
    fn a_spread_is_two_pages_side_by_side_on_one_row() {
        let pages = [LETTER; 5];
        let layout = Layout::continuous(&pages, 1.0, 1300.);
        // Page 1 alone on its row, centred like every page of the column.
        let first = layout.page(0).unwrap();
        assert_eq!((first.x, first.y, first.w), (344., 0., 612.));
        // Pages 2 and 3 on the row under it: the same top, one gap apart.
        let (second, third) = (layout.page(1).unwrap(), layout.page(2).unwrap());
        assert_eq!(second.y, third.y);
        assert_eq!(third.x, second.right() + SPREAD_GAP);
        assert!(second.x > 0. && third.right() < layout.width);
        // The row is as tall as its tallest page, and the next one follows.
        assert_eq!(layout.page(3).unwrap().y, second.y + second.h + PAGE_GAP);
        assert_eq!(layout.height, second.y + second.h + PAGE_GAP + 792.);
        // Fit width in the two-page mode fits both pages and their gap.
        let fitted = fit_spread_scale(FitMode::Width, &pages, &spread_pages(1, 5), (1000., 600.));
        assert!((fitted - 990. / 1224.).abs() < 1e-6);
        // Fit height keeps the pair's height in view.
        let tall = fit_spread_scale(FitMode::Height, &pages, &spread_pages(1, 5), (1000., 396.));
        assert!((tall - 396. / 792.).abs() < 1e-6);
    }

    /// The book shows one spread: the sheet is the viewport, the pair centred
    /// in it, and only that spread's pages have boxes.
    #[test]
    fn the_book_lays_out_one_spread_centred_in_the_view() {
        let pages = [LETTER; 12];
        let layout = Layout::spread(&pages, 1.0, (1224. + SPREAD_GAP, 900.), 4);
        // Page 5 (0-based 4) is on spread 2 with page 4 (0-based 3).
        assert_eq!(layout.spread_at(4), Some(3..5));
        assert_eq!(layout.page(2), None);
        assert_eq!(layout.page(5), None);
        let (left, right) = (layout.page(3).unwrap(), layout.page(4).unwrap());
        assert_eq!(left.y, right.y);
        assert_eq!(layout.width, 1234.);
        assert_eq!(left.x, 0.);
        assert_eq!(layout.height, 900., "the sheet fills the viewport");
        // Smaller than the viewport: centred both ways.
        let centred = Layout::spread(&pages, 0.5, (800., 500.), 3);
        let page = centred.page(3).unwrap();
        assert!((page.x - (800. - (306. + 10. + 306.)) / 2.).abs() < 0.01);
        assert!((page.y - (500. - 396.) / 2.).abs() < 0.01);
        // A page on spread 0 is alone on a row centred under the pair.
        let alone = Layout::spread(&pages, 1.0, (1234., 900.), 0);
        assert_eq!(alone.page(0).unwrap().x, (1234. - 612.) / 2.);
        assert_eq!(Layout::spread(&[], 1.0, (800., 600.), 0).len(), 0);
    }

    /// A point on either page of a spread is read on that page, across the
    /// gap between them, and the scroll's page follows the row in view while
    /// the navigated page stays the one the page field shows.
    #[test]
    fn points_and_scroll_follow_the_page_under_them_in_a_spread() {
        let pages = [LETTER; 12];
        let layout = Layout::continuous(&pages, 1.0, 1234.);
        let (left, right) = (layout.page(1).unwrap(), layout.page(2).unwrap());
        let middle = left.y + left.h / 2.;
        assert_eq!(layout.page_near(left.x + 10., middle), 1);
        assert_eq!(layout.page_near(right.x + 10., middle), 2);
        // The gap between them belongs to the nearer page.
        assert_eq!(layout.page_near(right.x - 8., middle), 1);
        assert_eq!(layout.page_near(right.right() + 40., middle), 2);
        assert_eq!(
            layout.to_page(left.x + 10., middle).map(|place| place.0),
            Some(1)
        );
        // Go-to-page 3 stays page 3 while its spread is in view, and the
        // scroll reports the spread's first page once it moved off page 3.
        let top = left.y;
        assert_eq!(layout.current_page(top, 900., 2), 2, "page 3 kept");
        assert_eq!(layout.current_page(top, 100., 2), 2, "the same row");
        assert_eq!(layout.current_page(top + 900., 900., 2), 3, "next spread");
        assert_eq!(layout.current_page(0., 100., 7), 0, "the first spread");
        assert_eq!(layout.visible(top, 400.), 1..3);
    }

    /// A place carried between viewers keeps its page and point in the
    /// spreads too, so the separate window opens where the panel was.
    #[test]
    fn a_place_holds_its_page_point_in_the_spreads() {
        let pages = [LETTER; 12];
        let panel = Layout::continuous(&pages, 0.5, 469.);
        let window = Layout::continuous(&pages, 0.5, 744.);
        let top = panel.page(2).unwrap().y + panel.page(2).unwrap().h / 3.;
        let (sheet_x, sheet_y) = panel.to_sheet(2, 10., 264.).unwrap();
        let (page, x, y) = panel.page_point_near(sheet_x, sheet_y).unwrap();
        assert_eq!(page, 2);
        assert!((sheet_y - top).abs() < 0.01);
        // Another viewer shows the same page at the same point on it.
        let (_, landed_y) = window.to_sheet(page, x, y).unwrap();
        let landed = window.page(2).unwrap();
        assert!((landed_y - (landed.y + landed.h / 3.)).abs() < 0.01);
        // A zoom keeps it there, anchored at its own left edge.
        let after = Layout::continuous(&pages, 1.0, 744.);
        let next =
            super::super::anchored_scroll(&panel, &after, (0., top), (sheet_x, 0.), (744., 800.));
        let (page_after, _, y_after) = after
            .to_page(
                sheet_x + after.page(2).unwrap().x - panel.page(2).unwrap().x,
                next.1,
            )
            .unwrap();
        assert_eq!(page_after, 2);
        assert!((y_after - 792. / 3.).abs() < 1.0);
    }
}
