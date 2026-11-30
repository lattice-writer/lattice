//! How dark a page image's ink is drawn, band by band: the measure behind the
//! live preview's checks that a page is drawn in its own black, rather than
//! with a span of it mixed into the paper.
//!
//! A page's text is drawn in one ink, so every slice holding text reads the
//! same, and a span drawn lighter moves the slices it sits in while a figure
//! over the whole image would not notice. The smallest span this sees is one
//! band that holds no ordinary black at all: 32 slices of the image, so about
//! a line of body text on a fitted page, and a band holding black and grey
//! together keeps its black tenth and passes.

use gpui::RenderImage;

/// Ink darker than this in a page image, on a scale where 0 is black and 255
/// is the white paper every page of a LuaLaTeX document is drawn on.
const INK_CEILING: u8 = 200;

/// How many horizontal slices an image's ink is measured in.
const BANDS: usize = 32;

/// The least ink a slice needs to be measured at all.
const BAND_INK: usize = 64;

/// How much of its paper's contrast the palest band of text must keep: text
/// drawn lighter than half of paper is no longer the page's own black.
///
/// It is calibrated to the live layer's render, where the paragraph this run
/// types into measures 87.8 against a paper of 255, and a band drawn at two
/// thirds of a page's contrast measures 143.5; half of paper is 127.5, leaving
/// that band 12% past the limit and the healthy band 45% inside it. A page
/// raster is drawn with thicker stems and reads darker still.
pub(super) const INK_SHARE: f32 = 0.5;

/// An image's ink, band by band, on a scale where 0 is black and 255 is paper.
#[derive(Clone, Copy, Debug)]
pub(super) struct Ink {
    paper: f32,
    darkest: f32,
    lightest: f32,
}

impl Ink {
    /// Every band of text on a light page is drawn darker than `share` of the
    /// page's paper.
    pub(super) fn is_drawn_in_its_black(&self, share: f32) -> bool {
        self.paper >= 200. && self.lightest <= self.paper * share
    }

    /// Its numbers, as a check reports them.
    pub(super) fn detail(&self) -> serde_json::Value {
        serde_json::json!({
            "paper": self.paper,
            "darkest_band": self.darkest,
            "lightest_band": self.lightest,
        })
    }

    /// Somewhere on a light page, its ink reaches darker than `share` of the
    /// page's paper. A page washed out throughout fails this; a page with one
    /// pale span does not, which is what the band figures are for.
    pub(super) fn has_black_somewhere(&self, share: f32) -> bool {
        self.paper >= 200. && self.darkest <= self.paper * share
    }
}

/// How dark `image` is drawn, band by band, or `None` when it has no frame or
/// holds too little ink to say. A transparent pixel is left out: its colour is
/// black and would read as the darkest ink on the page.
pub(super) fn ink_of(image: &RenderImage) -> Option<Ink> {
    let bytes = image.as_bytes(0)?;
    let size = image.size(0);
    let (width, height) = (size.width.0.max(1) as usize, size.height.0.max(1) as usize);
    let covered = bytes.as_chunks::<4>().0.iter().filter(|pixel| pixel[3] > 0);
    let level = |pixel: &[u8; 4]| {
        ((u16::from(pixel[0]) + u16::from(pixel[1]) + u16::from(pixel[2])) / 3) as u8
    };
    let mut all: Vec<u8> = covered.map(level).collect();
    if all.len() < BAND_INK {
        return None;
    }
    all.sort_unstable();
    let paper = f32::from(all[all.len() / 2]);
    let mut bands: Vec<(f32, usize)> = Vec::new();
    for band in 0..BANDS {
        let rows = band * height / BANDS..(band + 1) * height / BANDS;
        let mut ink: Vec<u8> = rows
            .flat_map(|row| {
                bytes[row * width * 4..(row + 1) * width * 4]
                    .as_chunks::<4>()
                    .0
            })
            .filter(|pixel| pixel[3] > 0)
            .map(level)
            .filter(|ink| *ink < INK_CEILING)
            .collect();
        if ink.len() < BAND_INK {
            continue;
        }
        ink.sort_unstable();
        let tenth = ink.len().div_ceil(10);
        bands.push((
            ink[..tenth].iter().map(|ink| f32::from(*ink)).sum::<f32>() / tenth as f32,
            ink.len(),
        ));
    }
    let darkest = bands.iter().map(|(tenth, _)| *tenth).reduce(f32::min)?;
    let lightest = bands.iter().map(|(tenth, _)| *tenth).reduce(f32::max)?;
    Some(Ink {
        paper,
        darkest,
        lightest,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use smallvec::smallvec;

    /// A page `bands` bands tall and 64px across, white everywhere, with a
    /// 16px bar in each band at the value `bar` gives that band's index.
    fn page(bands: usize, bar: impl Fn(usize) -> u8) -> RenderImage {
        let (width, height) = (64u32, u32::try_from(bands * 8).expect("a page"));
        let mut pixels = vec![255u8; (width * height * 4) as usize];
        for band in 0..bands {
            for y in band * 8..band * 8 + 4 {
                for x in 0..16 {
                    let level = bar(band);
                    let at = ((y as u32 * width + x) * 4) as usize;
                    pixels[at..at + 4].copy_from_slice(&[level, level, level, 255]);
                }
            }
        }
        image_of(width, height, pixels)
    }

    fn image_of(width: u32, height: u32, bgra: Vec<u8>) -> RenderImage {
        let buffer = image::RgbaImage::from_raw(width, height, bgra).expect("a full frame");
        RenderImage::new(smallvec![image::Frame::new(buffer)])
    }

    #[test]
    fn a_page_drawn_in_black_reads_as_its_own_black_in_every_band() {
        let ink = ink_of(&page(BANDS, |_| 0)).expect("ink");
        assert_eq!(ink.paper, 255.);
        assert_eq!(ink.darkest, 0.);
        assert_eq!(ink.lightest, 0.);
        assert!(ink.is_drawn_in_its_black(INK_SHARE));
        assert!(ink.has_black_somewhere(INK_SHARE));
    }

    /// The defect: one span of the page lighter, the rest black. A band's
    /// measure sees it, and the page's darkest band does not.
    #[test]
    fn one_band_drawn_lighter_is_not_the_page_s_black() {
        let ink = ink_of(&page(BANDS, |band| if band == 7 { 138 } else { 0 })).expect("ink");
        assert_eq!(ink.lightest, 138.);
        assert_eq!(ink.darkest, 0.);
        assert!(!ink.is_drawn_in_its_black(INK_SHARE));
        assert!(ink.has_black_somewhere(INK_SHARE));
    }

    /// A transparent pixel's colour is black; counting it would make every
    /// page read as its own black whatever it was drawn in.
    #[test]
    fn a_transparent_page_holds_no_ink_to_measure() {
        let pixels = vec![0u8; (64 * 64 * 4) as usize];
        assert!(ink_of(&image_of(64, 64, pixels)).is_none());
    }

    #[test]
    fn a_page_too_small_to_measure_bands_says_nothing() {
        let mut pixels = vec![255u8; (8 * 8 * 4) as usize];
        for pixel in pixels.as_chunks_mut::<4>().0 {
            *pixel = [0, 0, 0, 255];
        }
        assert!(ink_of(&image_of(8, 8, pixels)).is_none());
    }
}
