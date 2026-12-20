//! Which previews and tiles a view wants, in the order to draw them: the
//! plan of darkline's viewer (`crates/view-core/src/tiles.rs`, MIT OR
//! Apache-2.0; see THIRD_PARTY_NOTICES.md), on this viewer's layout.
//!
//! A page is shown as a low-resolution **preview** of the whole page, the
//! same at every zoom, under sharp **tiles**: squares of [`TILE`] device
//! pixels at the exact scale the page is shown at, so each is one image
//! pixel to one device pixel.

use std::ops::Range;

use crate::pdf::engine::PixelRect;

/// A tile's side in device pixels.
pub(in crate::pdf) const TILE: u32 = 512;

/// The long side of a page's preview, in device pixels.
const PREVIEW_EDGE: f32 = 640.;

/// How wide a page's preview is drawn, in device pixels: its long side is
/// about [`PREVIEW_EDGE`] whatever the zoom, so one image serves every zoom
/// and a long scroll stays cheap. A tiny page is drawn at up to 1.5 times
/// its size in points, a huge one at no less than 0.2 times.
pub(in crate::pdf) fn preview_width(width_pt: f32, height_pt: f32) -> u32 {
    let scale = (PREVIEW_EDGE / width_pt.max(height_pt).max(1.)).clamp(0.2, 1.5);
    (width_pt * scale).round().max(1.) as u32
}

/// The whole page at the display's own resolution, in device pixels: a page
/// drawn `width_pt × scale` logical pixels across takes that many device
/// pixels times the window's `scale_factor`, rounded from the layout's own
/// width to the nearest device pixel so the image and the pixels it is drawn
/// into differ by at most half a pixel.
pub(in crate::pdf) fn full_size(
    width_pt: f32,
    height_pt: f32,
    scale: f32,
    scale_factor: f32,
) -> (u32, u32) {
    (
        (width_pt * scale * scale_factor).round().max(1.) as u32,
        (height_pt * scale * scale_factor).round().max(1.) as u32,
    )
}

/// The part of a page of `full` device pixels that tile (`col`, `row`)
/// covers; the last column and row are cut to the page's edge.
pub(in crate::pdf) fn tile_region(full: (u32, u32), col: u32, row: u32) -> PixelRect {
    let (x, y) = (col * TILE, row * TILE);
    PixelRect {
        x,
        y,
        w: TILE.min(full.0.saturating_sub(x)).max(1),
        h: TILE.min(full.1.saturating_sub(y)).max(1),
    }
}

/// A page laid out: its box on the sheet (logical pixels) and its size in
/// device pixels at the scale tiles are drawn at.
#[derive(Clone, Copy, Debug)]
pub(in crate::pdf) struct PageBox {
    pub page: usize,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub full: (u32, u32),
}

/// What the viewport shows of the sheet (logical pixels).
#[derive(Clone, Copy, Debug)]
pub(in crate::pdf) struct Area {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
}

impl Area {
    fn centre(&self) -> (f32, f32) {
        ((self.x0 + self.x1) / 2., (self.y0 + self.y1) / 2.)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(in crate::pdf) enum Kind {
    Preview,
    Tile { col: u32, row: u32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(in crate::pdf) struct Want {
    pub page: usize,
    pub kind: Kind,
}

/// The tiles of `page` that meet `area`, as (column, row).
fn tiles_meeting(page: &PageBox, area: &Area) -> Vec<(u32, u32)> {
    if page.w <= 0. || page.h <= 0. {
        return Vec::new();
    }
    let (kx, ky) = (page.full.0 as f32 / page.w, page.full.1 as f32 / page.h);
    let span = |from: f32, to: f32, origin: f32, k: f32, full: u32| {
        let (from, to) = (
            ((from - origin) * k).max(0.),
            ((to - origin) * k).min(full as f32),
        );
        (to > from).then(|| (from / TILE as f32).floor() as u32..(to / TILE as f32).ceil() as u32)
    };
    let (Some(cols), Some(rows)) = (
        span(area.x0, area.x1, page.x, kx, page.full.0),
        span(area.y0, area.y1, page.y, ky, page.full.1),
    ) else {
        return Vec::new();
    };
    rows.flat_map(|row| cols.clone().map(move |col| (col, row)))
        .collect()
}

/// The wants of a view, in the lists they are drawn in: previews of what is
/// on screen, its tiles from the middle out, previews a screen above and
/// below, and tiles half a screen beyond the top and bottom.
#[derive(Debug, Default, PartialEq)]
pub(in crate::pdf) struct Plan {
    pub visible_previews: Vec<Want>,
    pub visible_tiles: Vec<Want>,
    pub near_previews: Vec<Want>,
    pub ahead_tiles: Vec<Want>,
}

/// Plan the draws of `pages` (every page within a screen of `view`) with
/// `visible` of them on screen. `tiles` is false while a zoom has not
/// settled, when only previews are wanted.
pub(in crate::pdf) fn plan(
    pages: &[PageBox],
    visible: &Range<usize>,
    view: Area,
    tiles: bool,
) -> Plan {
    let (cx, cy) = view.centre();
    let height = view.y1 - view.y0;
    let from_centre = |x: f32, y: f32| (x - cx).powi(2) + (y - cy).powi(2);
    let page_distance = |page: &PageBox| from_centre(page.x + page.w / 2., page.y + page.h / 2.);
    let tile_distance = |want: &Want, page: &PageBox| match want.kind {
        Kind::Tile { col, row } => {
            let region = tile_region(page.full, col, row);
            let (kx, ky) = (page.full.0 as f32 / page.w, page.full.1 as f32 / page.h);
            from_centre(
                page.x + (region.x as f32 + region.w as f32 / 2.) / kx,
                page.y + (region.y as f32 + region.h as f32 / 2.) / ky,
            )
        }
        Kind::Preview => page_distance(page),
    };
    let sorted = |mut wants: Vec<(Want, f32)>| -> Vec<Want> {
        wants.sort_by(|a, b| a.1.total_cmp(&b.1));
        wants.into_iter().map(|(want, _)| want).collect()
    };
    let page_of = |index: usize| pages.iter().find(|page| page.page == index);

    let previews = |on_screen: bool| {
        sorted(
            pages
                .iter()
                .filter(|page| visible.contains(&page.page) == on_screen)
                .map(|page| {
                    (
                        Want {
                            page: page.page,
                            kind: Kind::Preview,
                        },
                        page_distance(page),
                    )
                })
                .collect(),
        )
    };
    let mut plan = Plan {
        visible_previews: previews(true),
        near_previews: previews(false),
        ..Plan::default()
    };
    if !tiles {
        return plan;
    }
    let tiles_in = |area: Area, skip: &[Want]| -> Vec<Want> {
        sorted(
            pages
                .iter()
                .flat_map(|page| {
                    tiles_meeting(page, &area)
                        .into_iter()
                        .map(|(col, row)| Want {
                            page: page.page,
                            kind: Kind::Tile { col, row },
                        })
                })
                .filter(|want| !skip.contains(want))
                .filter_map(|want| {
                    let page = page_of(want.page)?;
                    Some((want, tile_distance(&want, page)))
                })
                .collect(),
        )
    };
    plan.visible_tiles = tiles_in(view, &[]);
    let ahead = Area {
        y0: view.y0 - height / 2.,
        y1: view.y1 + height / 2.,
        ..view
    };
    plan.ahead_tiles = tiles_in(ahead, &plan.visible_tiles);
    plan
}

#[cfg(test)]
mod tests {
    use super::*;

    const LETTER: (f32, f32) = (612., 792.);

    fn page(index: usize, y: f32, scale: f32, factor: f32) -> PageBox {
        PageBox {
            page: index,
            x: 0.,
            y,
            w: LETTER.0 * scale,
            h: LETTER.1 * scale,
            full: full_size(LETTER.0, LETTER.1, scale, factor),
        }
    }

    // The preview's long side is 640 px at every zoom, with the page's
    // proportions, and a page too small or too large for the clamp keeps it
    // between 0.2 and 1.5 times its points.
    #[test]
    fn a_preview_is_about_640_px_on_its_long_side() {
        assert_eq!(preview_width(612., 792.), 495);
        assert_eq!(preview_width(842., 595.), 640);
        assert_eq!(preview_width(100., 100.), 150);
        assert_eq!(preview_width(10_000., 5_000.), 2000);
    }

    // At 200% on a 2x display a letter page is 2448 × 3168 device pixels:
    // 5 columns and 7 rows of tiles, the last ones cut to the page.
    #[test]
    fn the_tiles_of_a_page_cover_it_exactly_once() {
        let full = full_size(LETTER.0, LETTER.1, 2., 2.);
        assert_eq!(full, (2448, 3168));
        assert_eq!(
            tile_region(full, 4, 6),
            PixelRect {
                x: 2048,
                y: 3072,
                w: 400,
                h: 96
            }
        );
        let area: u64 = (0..7)
            .flat_map(|row| (0..5).map(move |col| (col, row)))
            .map(|(col, row)| {
                let region = tile_region(full, col, row);
                u64::from(region.w) * u64::from(region.h)
            })
            .sum();
        assert_eq!(area, 2448 * 3168);
    }

    // The tiles asked for are those the viewport meets, nearest the middle
    // first: the view 1000 × 800 at the top of page 0, 200% on a 2x display.
    #[test]
    fn visible_tiles_go_from_the_middle_out() {
        let pages = [page(0, 0., 2., 2.), page(1, 1600., 2., 2.)];
        let view = Area {
            x0: 0.,
            y0: 0.,
            x1: 1000.,
            y1: 800.,
        };
        let plan = plan(&pages, &(0..1), view, true);
        // 1000 × 800 logical px is 2000 × 1600 device px: 4 columns, 4 rows.
        assert_eq!(plan.visible_tiles.len(), 16);
        assert!(plan.visible_tiles.iter().all(|want| want.page == 0
            && matches!(want.kind, Kind::Tile { col, row } if col < 4 && row < 4)));
        // The middle of the view, (500, 400) logical = (1000, 800) device, is
        // the corner shared by tiles (1, 1), (2, 1), (1, 2) and (2, 2).
        let first_four: Vec<_> = plan.visible_tiles[..4]
            .iter()
            .map(|want| want.kind)
            .collect();
        for kind in [(1, 1), (2, 1), (1, 2), (2, 2)] {
            assert!(
                first_four.contains(&Kind::Tile {
                    col: kind.0,
                    row: kind.1
                }),
                "{first_four:?}"
            );
        }
        // Half a screen below is more of page 0, none of it a second time.
        assert!(
            plan.ahead_tiles
                .iter()
                .all(|want| !plan.visible_tiles.contains(want))
        );
        assert!(!plan.ahead_tiles.is_empty());
    }

    // Previews cover the pages on screen first and those a screen away
    // after the tiles on screen; before a zoom settles there are no tiles.
    #[test]
    fn previews_go_around_the_tiles() {
        let pages = [
            page(0, 0., 1., 1.),
            page(1, 800., 1., 1.),
            page(2, 1600., 1., 1.),
        ];
        let view = Area {
            x0: 0.,
            y0: 800.,
            x1: 612.,
            y1: 1500.,
        };
        let settled = plan(&pages, &(1..2), view, true);
        assert_eq!(
            settled.visible_previews,
            vec![Want {
                page: 1,
                kind: Kind::Preview
            }]
        );
        assert_eq!(settled.near_previews.len(), 2);
        assert!(!settled.visible_tiles.is_empty());
        let moving = plan(&pages, &(1..2), view, false);
        assert!(moving.visible_tiles.is_empty() && moving.ahead_tiles.is_empty());
        assert_eq!(moving.visible_previews, settled.visible_previews);
    }

    // A view past the page's edge meets no tile of it.
    #[test]
    fn a_page_outside_the_view_has_no_tiles() {
        let pages = [page(0, 0., 1., 1.)];
        let view = Area {
            x0: 0.,
            y0: 900.,
            x1: 600.,
            y1: 1500.,
        };
        assert!(plan(&pages, &(0..0), view, true).visible_tiles.is_empty());
    }
}
