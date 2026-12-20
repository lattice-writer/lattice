//! Dark pages: the PDF read as light type on a dark page, one choice for
//! every PDF viewer in every window, off until the reader turns it on
//! (`src/pdf/pdf-dark-pages.ts`).
//!
//! The Tauri app draws the pages as PDF.js paints them and turns them dark
//! with a CSS filter on their canvases, `invert(0.86) hue-rotate(180deg)`
//! (`--pdf-dark-page-filter`): lightness flips and hue stays, so a red curve
//! stays red. Here the same two filter functions are applied to the bitmap
//! PDFium draws, in sRGB as CSS applies its shorthand filters, with the
//! matrices the Filter Effects spec gives them. Everything drawn over the
//! pages (the SyncTeX mark, search hits, the selection) keeps its own colour.

use std::sync::atomic::{AtomicBool, Ordering};

use super::engine::PixelRect;

/// The page's ground before its bitmap is drawn: what the filter makes of
/// white (`--dark-page`).
pub const DARK_PAGE: u32 = 0x242424;
/// The SyncTeX mark on a dark page, which the light theme's accent would
/// sink into (`--dark-page-mark`).
pub const DARK_PAGE_MARK: u32 = 0xe7e7e4;

// The inks drawn over a dark page (`--dark-page-annotation` and its
// siblings). The chrome's palette answers for the theme in use, and a light
// theme's amber sinks into the dark page as surely as its accent would, so
// the annotations the PDF draws take these instead while pages are dark.
pub const DARK_PAGE_ANNOTATION: u32 = 0xf2b65e;
pub const DARK_PAGE_PROPOSED: u32 = 0x8fa5ff;
pub const DARK_PAGE_ASKED: u32 = 0xbba3f2;
pub const DARK_PAGE_ACCEPTED: u32 = 0x66bd99;
pub const DARK_PAGE_PIN_TEXT: u32 = 0x1a1a1c;

const INVERT: f32 = 0.86;

/// `hue-rotate(180deg)`: the spec's matrix with cos = −1, sin = 0. Each row
/// sums to 1, so a grey stays grey.
const HUE_ROTATE_180: [[f32; 3]; 3] = [
    [-0.574, 1.430, 0.144],
    [0.426, 0.430, 0.144],
    [0.426, 1.430, -0.856],
];

/// One pixel through the filter, channels from 0 to 1 in RGB order.
pub fn filter(rgb: [f32; 3]) -> [f32; 3] {
    // invert(a): a + c·(1 − 2a), per channel.
    let inverted = rgb.map(|c| INVERT + c * (1. - 2. * INVERT));
    HUE_ROTATE_180.map(|row| {
        (row[0] * inverted[0] + row[1] * inverted[1] + row[2] * inverted[2]).clamp(0., 1.)
    })
}

/// Turn a page bitmap dark in place. PDFium's bitmaps are BGRA, the order
/// GPUI uploads, and opaque: a page is drawn on its white ground.
pub fn darken_bgra(pixels: &mut [u8]) {
    // A table per output channel and input channel would be nine of 256
    // entries; the bitmap is a few million pixels at most, and plain float
    // arithmetic over it takes a few milliseconds on the PDFium thread.
    for pixel in pixels.as_chunks_mut::<4>().0 {
        let rgb = [pixel[2], pixel[1], pixel[0]].map(|c| f32::from(c) / 255.);
        let [r, g, b] = filter(rgb).map(|c| (c * 255.).round() as u8);
        pixel[0] = b;
        pixel[1] = g;
        pixel[2] = r;
    }
}

/// An image this share of the page across and down is a scan of a page, not
/// a picture on one.
const PAGE_SIZED: f32 = 0.9;
/// Samples read from an image's drawn pixels; darkline reads as many.
const SAMPLES: usize = 4096;

/// `darken_bgra_keeping_photos` for a tile of a page drawn `width_px` across,
/// the page and its images' bounds (`[left, top, right, bottom]`) in points.
pub fn darken_page_part(
    pixels: &mut [u8],
    tile: PixelRect,
    width_px: u32,
    page_points: (f32, f32),
    images: &[[f32; 4]],
) {
    let scale = width_px as f32 / page_points.0;
    let page_px = (width_px as f32, page_points.1 * scale);
    let images: Vec<[f32; 4]> = images.iter().map(|b| b.map(|v| v * scale)).collect();
    darken_bgra_keeping_photos(pixels, tile, page_px, &images);
}

/// Turn a drawn part of a page dark, keeping the pixels of images that are
/// photographs in the colours they were drawn in.
///
/// `tile` is where `pixels` sit on the page and `page_px` the page's size,
/// both in device pixels; `images` are the images' bounds on the page,
/// `[left, top, right, bottom]` in the same pixels.
pub fn darken_bgra_keeping_photos(
    pixels: &mut [u8],
    tile: PixelRect,
    page_px: (f32, f32),
    images: &[[f32; 4]],
) {
    let photos: Vec<PixelRect> = images
        .iter()
        .filter_map(|bounds| photo_in_tile(pixels, tile, page_px, *bounds))
        .collect();
    let kept: Vec<Vec<u8>> = photos.iter().map(|r| rows(pixels, tile.w, r)).collect();
    darken_bgra(pixels);
    for (photo, original) in photos.iter().zip(&kept) {
        let row = photo.w as usize * 4;
        for (n, line) in original.chunks_exact(row).enumerate() {
            let at = ((photo.y as usize + n) * tile.w as usize + photo.x as usize) * 4;
            pixels[at..at + row].copy_from_slice(line);
        }
    }
}

/// The part of `bounds` inside the tile (tile pixels), if it holds a photo.
fn photo_in_tile(
    pixels: &[u8],
    tile: PixelRect,
    page_px: (f32, f32),
    bounds: [f32; 4],
) -> Option<PixelRect> {
    let [left, top, right, bottom] = bounds;
    if right - left >= PAGE_SIZED * page_px.0 && bottom - top >= PAGE_SIZED * page_px.1 {
        return None;
    }
    let x0 = (left - tile.x as f32).floor().max(0.) as u32;
    let y0 = (top - tile.y as f32).floor().max(0.) as u32;
    let x1 = (right - tile.x as f32).ceil().clamp(0., tile.w as f32) as u32;
    let y1 = (bottom - tile.y as f32).ceil().clamp(0., tile.h as f32) as u32;
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let rect = PixelRect {
        x: x0,
        y: y0,
        w: x1 - x0,
        h: y1 - y0,
    };
    (!looks_like_paper(pixels, tile.w, &rect)).then_some(rect)
}

fn rows(pixels: &[u8], width: u32, rect: &PixelRect) -> Vec<u8> {
    let mut out = Vec::with_capacity(rect.w as usize * rect.h as usize * 4);
    for y in rect.y..rect.y + rect.h {
        let at = (y as usize * width as usize + rect.x as usize) * 4;
        out.extend_from_slice(&pixels[at..at + rect.w as usize * 4]);
    }
    out
}

/// Whether the drawn pixels in `rect` are mostly near white with some near
/// black and hardly any colour: a chart or a drawing on a white ground, or a
/// scanned page, which belong with the page. The thresholds are darkline's
/// for a scan (`night.rs`, `adapt`).
fn looks_like_paper(pixels: &[u8], width: u32, rect: &PixelRect) -> bool {
    let total = rect.w as u64 * rect.h as u64;
    let count = total.min(SAMPLES as u64);
    let (mut paper, mut dark, mut coloured) = (0u64, 0u64, 0u64);
    // A regular stride along a text scan can land between every line, so
    // each sample sits at a pseudo-random place in its own stretch.
    let mut seed = 17u32;
    for n in 0..count {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let i = (n * 65536 + u64::from(seed >> 16)) * total / (count * 65536);
        let (x, y) = (
            rect.x as u64 + i % u64::from(rect.w),
            rect.y as u64 + i / u64::from(rect.w),
        );
        let at = ((y * u64::from(width) + x) * 4) as usize;
        let (b, g, r) = (pixels[at], pixels[at + 1], pixels[at + 2]);
        let luma = ((54 * u16::from(r) + 183 * u16::from(g) + 19 * u16::from(b) + 128) >> 8) as u8;
        let spread = r.max(g).max(b) - r.min(g).min(b);
        // Cream stock and the pale ground of a scan are paper too.
        coloured += u64::from(spread > if luma >= 200 { 64 } else { 28 });
        paper += u64::from(luma >= 200);
        dark += u64::from(luma <= 80);
    }
    paper * 100 >= count * 56 && (paper + dark) * 100 >= count * 78 && coloured * 100 <= count * 8
}

static DARK_PAGES: AtomicBool = AtomicBool::new(false);

/// Set when the reader turns dark pages on or off; every viewer observes it.
pub struct DarkPages;

impl gpui::Global for DarkPages {}

/// Whether pages are drawn dark, in every viewer.
pub fn enabled() -> bool {
    DARK_PAGES.load(Ordering::Relaxed)
}

/// Turn dark pages on or off in every viewer, and remember it.
pub fn toggle(cx: &mut gpui::App) {
    let dark = !enabled();
    super::preferences::update(|preferences| preferences.dark_pages = dark);
    // Every viewer follows (`observe_global` in `PdfView::new`).
    cx.set_global(DarkPages);
}

pub(super) fn set_enabled(dark: bool) {
    DARK_PAGES.store(dark, Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn byte(rgb: [f32; 3]) -> [u8; 3] {
        rgb.map(|c| (c * 255.).round() as u8)
    }

    #[test]
    fn white_paper_turns_the_dark_page_token() {
        let [r, g, b] = byte(filter([1., 1., 1.]));
        assert_eq!(u32::from_be_bytes([0, r, g, b]), DARK_PAGE);
    }

    #[test]
    fn black_type_turns_light_and_greys_stay_grey() {
        assert_eq!(byte(filter([0., 0., 0.])), [219, 219, 219]);
        let [r, g, b] = filter([0.4, 0.4, 0.4]);
        assert!((r - g).abs() < 1e-4 && (g - b).abs() < 1e-4);
    }

    #[test]
    fn a_red_curve_stays_red() {
        let [r, g, b] = filter([0.8, 0.1, 0.1]);
        assert!(r > g && r > b, "{r} {g} {b}");
    }

    #[test]
    fn bgra_bitmaps_keep_their_byte_order_and_alpha() {
        let mut pixels = [255, 255, 255, 255, 0, 0, 204, 255];
        darken_bgra(&mut pixels);
        assert_eq!(&pixels[..4], &[0x24, 0x24, 0x24, 255]);
        // Red (B=0, G=0, R=204) keeps red as its strongest channel.
        assert!(pixels[6] > pixels[4] && pixels[6] > pixels[5]);
        assert_eq!(pixels[7], 255);
    }

    /// A 64 × 64 BGRA tile of `colour(x, y)` RGB.
    fn tile_of(colour: impl Fn(u32, u32) -> [u8; 3]) -> Vec<u8> {
        (0..64 * 64)
            .flat_map(|n| {
                let [r, g, b] = colour(n % 64, n / 64);
                [b, g, r, 255]
            })
            .collect()
    }

    const TILE: PixelRect = PixelRect {
        x: 0,
        y: 0,
        w: 64,
        h: 64,
    };

    /// A sunset's gradient: every pixel a different warm colour.
    fn photo(x: u32, y: u32) -> [u8; 3] {
        [255 - (y * 2) as u8, 90 + (x * 2) as u8, 40 + (y + x) as u8]
    }

    /// A chart: white ground, black axes, a thin blue curve.
    fn chart(x: u32, y: u32) -> [u8; 3] {
        match (x, y) {
            (4, _) | (_, 60) => [0, 0, 0],
            (x, y) if x == y => [30, 60, 200],
            _ => [255, 255, 255],
        }
    }

    fn filtered(bgra: &[u8]) -> Vec<u8> {
        let mut out = bgra.to_vec();
        darken_bgra(&mut out);
        out
    }

    // The ask: photos keep their colours on dark pages.
    #[test]
    fn a_photo_keeps_its_colours_and_the_page_around_it_turns_dark() {
        let mut pixels = tile_of(|x, y| {
            if (8..56).contains(&x) && (8..56).contains(&y) {
                photo(x, y)
            } else {
                [255, 255, 255]
            }
        });
        let light = pixels.clone();
        let dark = filtered(&light);
        darken_bgra_keeping_photos(&mut pixels, TILE, (400., 400.), &[[8., 8., 56., 56.]]);
        let at = |bytes: &[u8], x: usize, y: usize| bytes[(y * 64 + x) * 4..][..4].to_vec();
        assert_eq!(at(&pixels, 30, 30), at(&light, 30, 30));
        assert_eq!(at(&pixels, 8, 55), at(&light, 8, 55));
        assert_eq!(at(&pixels, 2, 2), at(&dark, 2, 2));
        assert_eq!(at(&pixels, 56, 56), at(&dark, 56, 56));
    }

    #[test]
    fn a_chart_on_white_paper_turns_dark_with_the_page() {
        let light = tile_of(chart);
        let mut pixels = light.clone();
        darken_bgra_keeping_photos(&mut pixels, TILE, (400., 400.), &[[0., 0., 64., 64.]]);
        assert_eq!(pixels, filtered(&light));
    }

    #[test]
    fn a_photo_as_big_as_the_page_turns_dark_like_a_scan() {
        let light = tile_of(photo);
        let mut pixels = light.clone();
        darken_bgra_keeping_photos(&mut pixels, TILE, (64., 64.), &[[0., 0., 64., 64.]]);
        assert_eq!(pixels, filtered(&light));
    }

    // A tile is cut from the page, so an image is found by the page's pixels.
    #[test]
    fn a_tile_finds_the_part_of_a_photo_that_lies_in_it() {
        let light = tile_of(photo);
        let mut pixels = light.clone();
        let tile = PixelRect {
            x: 512,
            y: 1024,
            w: 64,
            h: 64,
        };
        // The photo covers the tile's left half only.
        darken_bgra_keeping_photos(
            &mut pixels,
            tile,
            (2000., 3000.),
            &[[400., 900., 544., 1200.]],
        );
        let at = |bytes: &[u8], x: usize| bytes[(10 * 64 + x) * 4..][..4].to_vec();
        assert_eq!(at(&pixels, 31), at(&light, 31));
        assert_eq!(at(&pixels, 32), at(&filtered(&light), 32));
    }

    #[test]
    fn a_page_with_no_images_is_filtered_whole() {
        let light = tile_of(chart);
        let mut pixels = light.clone();
        darken_bgra_keeping_photos(&mut pixels, TILE, (400., 400.), &[]);
        assert_eq!(pixels, filtered(&light));
    }
}
