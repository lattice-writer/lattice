//! What a viewer says of the images it holds, for the scenarios that check
//! the pages are drawn sharp, in the right colours and within the cache.

use super::{
    cache::{Tile, cache_bytes},
    *,
};

impl PdfView {
    /// The pages holding an image now.
    pub fn held_pages(&self) -> Vec<usize> {
        self.pages
            .iter()
            .enumerate()
            .filter(|(_, slot)| slot.preview.is_some() || !slot.tiles.is_empty())
            .map(|(ix, _)| ix)
            .collect()
    }

    /// The pages holding a tile that is an image, not only a colour.
    pub fn tiled_pages(&self) -> Vec<usize> {
        self.pages
            .iter()
            .enumerate()
            .filter(|(_, slot)| slot.tiles.values().any(|tile| tile.image.is_some()))
            .map(|(ix, _)| ix)
            .collect()
    }

    /// Whether `page` is drawn as the zoom rests at: a preview, tiles, and no
    /// draw of it still asked for.
    pub fn page_drawn(&self, page: usize) -> bool {
        self.render_scale == self.scale
            && self.pages.get(page).is_some_and(|slot| {
                slot.preview.is_some() && !slot.tiles.is_empty() && !self.drawing.is_drawing(page)
            })
    }

    /// The bytes of page images every viewer in the app holds, which stay
    /// under [`CACHE_LIMIT_BYTES`] once each has synced its pages.
    pub fn cache_bytes(&self) -> usize {
        cache_bytes()
    }

    /// The tile of `page` drawn last.
    fn newest_tile(&self, page: usize) -> Option<&Tile> {
        self.pages
            .get(page)?
            .tiles
            .values()
            .max_by_key(|tile| tile.arrived)
    }

    /// The width of `page` in device pixels at the scale its tiles were last
    /// drawn at.
    pub fn raster_width(&self, page: usize) -> Option<u32> {
        self.newest_tile(page).map(|tile| tile.full_width)
    }

    /// Device pixels per logical pixel in `page`'s tiles as last drawn: the
    /// window's scale factor once they match the zoom, for a scenario that
    /// checks the pages are drawn sharp on a Retina screen.
    pub fn image_density(&self, page: usize) -> Option<f32> {
        let rect = self.layout.page(page)?;
        (rect.w > 0.)
            .then(|| {
                self.newest_tile(page)
                    .map(|tile| tile.full_width as f32 / rect.w)
            })
            .flatten()
    }

    /// Whether every image held is drawn in the pages' colours as they are
    /// now (dark or not), and there is one.
    pub fn images_follow_dark_pages(&self) -> bool {
        let dark: Vec<bool> = self
            .pages
            .iter()
            .flat_map(|slot| {
                slot.preview
                    .iter()
                    .map(|preview| preview.dark)
                    .chain(slot.tiles.values().map(|tile| tile.dark))
            })
            .collect();
        !dark.is_empty() && dark.iter().all(|dark| *dark == self.dark)
    }

    /// `page`'s preview as held (BGRA, as GPUI uploads it) and whether it
    /// was drawn dark.
    pub fn page_image(&self, page: usize) -> Option<(Arc<RenderImage>, bool)> {
        let preview = self.pages.get(page)?.preview.as_ref()?;
        Some((preview.image.clone(), preview.dark))
    }

    /// The images of `page`'s tiles that are not one colour (BGRA, as GPUI
    /// uploads them), those drawn last in the same page colours, and whether
    /// they were drawn dark, for a scenario that samples the page's colours.
    pub fn page_tile_images(&self, page: usize) -> Option<(Vec<Arc<RenderImage>>, bool)> {
        let dark = self.newest_tile(page)?.dark;
        let images = self
            .pages
            .get(page)?
            .tiles
            .values()
            .filter(|tile| tile.dark == dark)
            .filter_map(|tile| tile.image.clone())
            .collect();
        Some((images, dark))
    }

    /// Pages whose images are on screen at the size they are shown.
    #[cfg(all(target_os = "macos", feature = "offscreen-shots"))]
    pub fn pages_drawn(&self) -> usize {
        self.pages
            .iter()
            .enumerate()
            .filter(|(page, slot)| slot.preview.is_some() && !self.drawing.is_drawing(*page))
            .count()
    }
}
