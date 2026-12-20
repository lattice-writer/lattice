//! Keeping what the viewers hold under the app's one byte limit: this
//! viewer's count of it, and, over it, which images go (`cache.rs`).

use gpui::WeakEntity;

use super::{
    cache::{Candidate, JobKey, TileSpot, cache_bytes, cache_limit, other_viewers, victims},
    pages::PageSlot,
    *,
};

/// An image a viewer may let go of, where it sits and how long it has been
/// unused.
struct Idle {
    page: usize,
    spot: Option<TileSpot>,
    used: u64,
    bytes: usize,
}

impl PdfView {
    /// Count what this viewer holds now against the shared total, for a
    /// change that drops its pages outside `trim`.
    pub(in crate::pdf) fn recount(&mut self) {
        self.drawing.held.set(self.cache_total());
    }

    /// The bytes of images this viewer holds, the live preview's over them
    /// included.
    fn cache_total(&self) -> usize {
        self.pages.iter().map(PageSlot::bytes).sum::<usize>()
            + self.live.as_ref().map_or(0, |layer| layer.bytes())
    }

    /// Count this viewer's images against the limit all viewers share, and,
    /// over it, let go of images in the whole app, tiles before previews and
    /// the longest unused first: any image of a viewer its host has out of
    /// sight, and of a viewer on screen (this one included) only what it does
    /// not want now, never what a viewer on screen wants.
    pub(in crate::pdf) fn trim(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        loop {
            self.recount();
            let held = cache_bytes();
            if held <= cache_limit() {
                return;
            }
            // Owner 0 is this viewer.
            let mut owners: Vec<Option<WeakEntity<PdfView>>> = vec![None];
            let mut candidates = Vec::new();
            let mut places: Vec<(usize, usize, Option<TileSpot>)> = Vec::new();
            let mut add = |owner: usize, idle: Vec<Idle>| {
                for image in idle {
                    candidates.push(Candidate {
                        preview: image.spot.is_none(),
                        used: image.used,
                        bytes: image.bytes,
                        id: places.len(),
                    });
                    places.push((owner, image.page, image.spot));
                }
            };
            add(0, self.idle_images());
            for other in other_viewers(cx.entity_id(), cx) {
                if let Ok(idle) = other.update(cx, |view, _| view.idle_images()) {
                    owners.push(Some(other));
                    add(owners.len() - 1, idle);
                }
            }
            let chosen = victims(candidates, held - cache_limit());
            if chosen.is_empty() {
                return;
            }
            let mut elsewhere: Vec<Vec<(usize, Option<TileSpot>)>> = vec![Vec::new(); owners.len()];
            for id in chosen {
                let (owner, page, spot) = places[id];
                if owner == 0 {
                    self.release_image(page, spot, window);
                } else {
                    elsewhere[owner].push((page, spot));
                }
            }
            for (owner, images) in elsewhere.into_iter().enumerate() {
                if let Some(other) = owners[owner].as_ref().filter(|_| !images.is_empty()) {
                    other
                        .update(cx, |view, cx| view.release_idle(&images, cx))
                        .ok();
                }
            }
            // An owner that could not be reached frees nothing: stop rather
            // than ask for the same images again.
            self.recount();
            if cache_bytes() >= held {
                return;
            }
        }
    }

    /// Tell the viewer whether its host has it out of sight (a tab behind
    /// another, a panel taken off screen). A viewer on screen is never made
    /// to let go of what it shows; a hidden one's images are the first to
    /// go, as it draws nothing to keep them new.
    pub(crate) fn set_hidden(&mut self, hidden: bool) {
        self.drawing.hidden = hidden;
    }

    /// Whether the app may take `key`'s image: any of a hidden viewer's, and
    /// of one on screen only those it does not want on screen now.
    fn can_release(&self, key: &JobKey) -> bool {
        self.drawing.hidden || !self.drawing.wanted.contains(key)
    }

    /// The images this viewer holds that may be let go of.
    fn idle_images(&self) -> Vec<Idle> {
        let mut idle = Vec::new();
        for (page, slot) in self.pages.iter().enumerate() {
            if let Some(preview) = &slot.preview {
                let key = JobKey::Preview {
                    page,
                    generation: preview.generation,
                    dark: preview.dark,
                };
                if self.can_release(&key) {
                    idle.push(Idle {
                        page,
                        spot: None,
                        used: preview.used,
                        bytes: preview.bytes(),
                    });
                }
            }
            for (spot, tile) in &slot.tiles {
                let key = JobKey::Tile {
                    page,
                    generation: tile.generation,
                    dark: tile.dark,
                    full_width: spot.0,
                    col: spot.1,
                    row: spot.2,
                };
                if tile.bytes() > 0 && self.can_release(&key) {
                    idle.push(Idle {
                        page,
                        spot: Some(*spot),
                        used: tile.used,
                        bytes: tile.bytes(),
                    });
                }
            }
        }
        idle
    }

    /// Let go of `images` at another viewer's asking, with no window of its
    /// own to hand: its live preview's images over them are swept the next
    /// time it syncs its pages.
    fn release_idle(&mut self, images: &[(usize, Option<TileSpot>)], cx: &mut Context<Self>) {
        for &(page, spot) in images {
            let Some(slot) = self.pages.get_mut(page) else {
                continue;
            };
            let image = match spot {
                None => slot.preview.take().map(|preview| preview.image),
                Some(spot) => slot.tiles.remove(&spot).and_then(|tile| tile.image),
            };
            if let Some(image) = image {
                cx.drop_image(image, None);
            }
        }
        self.recount();
        cx.notify();
    }

    /// Let go of one page image, and the live preview's over it.
    fn release_image(&mut self, page: usize, spot: Option<TileSpot>, window: &mut Window) {
        let Some(slot) = self.pages.get_mut(page) else {
            return;
        };
        match spot {
            None => {
                if let Some(preview) = slot.preview.take() {
                    window.drop_image(preview.image).ok();
                    if let Some(layer) = &mut self.live {
                        layer.release_base(page, window);
                    }
                }
            }
            Some(spot) => {
                if let Some(tile) = slot.tiles.remove(&spot) {
                    if let Some(image) = tile.image {
                        window.drop_image(image).ok();
                    }
                    if let Some(layer) = &mut self.live {
                        layer.release_tile(page, tile.region, tile.full_width, window);
                    }
                }
            }
        }
    }
}
