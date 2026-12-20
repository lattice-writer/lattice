//! The images a viewer holds, and the bytes all viewers hold together.
//!
//! Every PDF viewer in the app (the live PDF, each root document's tab, the
//! separate window, every main window) counts what its page images take
//! against one limit, [`CACHE_LIMIT_BYTES`]. A viewer over the limit lets go
//! of the least recently used images in the whole app, tiles before previews
//! as darkline's cache does (`crates/core/src/tiles.rs`, MIT OR Apache-2.0;
//! see THIRD_PARTY_NOTICES.md), from memory and from the GPU atlas. Images
//! are aged on one process-wide clock. What a viewer shows on screen goes
//! last, whoever's it is; a viewer never lets go of its own images it wants
//! on screen now, so the limit is soft. A viewer asked to let go of images
//! it was showing draws them again.

use std::sync::{
    Arc,
    atomic::{AtomicU64, AtomicUsize, Ordering},
};

use gpui::{App, EntityId, Global, RenderImage, WeakEntity};

use super::PdfView;

use crate::pdf::engine::PixelRect;

/// What every viewer's page images (and the live preview's over them) may
/// take together. The page window it replaced held up to about 39 MB at
/// 100% and 144 MB at 200%; the tiles on screen and half a screen beyond
/// are under this at both, and a viewer past it lets go of tiles out of
/// sight first.
pub const CACHE_LIMIT_BYTES: usize = 64 * 1024 * 1024;

static HELD: AtomicUsize = AtomicUsize::new(0);
static LIMIT: AtomicUsize = AtomicUsize::new(CACHE_LIMIT_BYTES);

/// The limit in force: [`CACHE_LIMIT_BYTES`] unless a scenario lowered it.
pub fn cache_limit() -> usize {
    LIMIT.load(Ordering::Relaxed)
}

/// Lower or restore the limit, so a scenario can make the cache let go of
/// images without a document big enough to fill 64 MB.
pub fn set_cache_limit(bytes: usize) {
    LIMIT.store(bytes, Ordering::Relaxed);
}
static CLOCK: AtomicU64 = AtomicU64::new(0);

/// Every viewer in the app, so one over the limit can reach the images of
/// those not drawing.
#[derive(Default)]
struct Viewers(Vec<WeakEntity<PdfView>>);

impl Global for Viewers {}

pub(in crate::pdf) fn register(view: WeakEntity<PdfView>, cx: &mut App) {
    let viewers = cx.default_global::<Viewers>();
    viewers.0.retain(|other| other.upgrade().is_some());
    viewers.0.push(view);
}

/// The viewers in the app but `me`.
pub(in crate::pdf) fn other_viewers(me: EntityId, cx: &App) -> Vec<WeakEntity<PdfView>> {
    cx.try_global::<Viewers>()
        .map(|viewers| {
            viewers
                .0
                .iter()
                .filter(|other| other.entity_id() != me)
                .cloned()
                .collect()
        })
        .unwrap_or_default()
}

/// A new reading of the use clock all viewers share.
pub(in crate::pdf) fn next_tick() -> u64 {
    CLOCK.fetch_add(1, Ordering::Relaxed) + 1
}

/// The bytes of page images held by every viewer in the process now.
pub fn cache_bytes() -> usize {
    HELD.load(Ordering::Relaxed)
}

/// A viewer's share of [`cache_bytes`], returned when the viewer goes.
#[derive(Default)]
pub(in crate::pdf) struct Held(usize);

impl Held {
    /// This viewer holds `bytes` now.
    pub(in crate::pdf) fn set(&mut self, bytes: usize) {
        if bytes >= self.0 {
            HELD.fetch_add(bytes - self.0, Ordering::Relaxed);
        } else {
            HELD.fetch_sub(self.0 - bytes, Ordering::Relaxed);
        }
        self.0 = bytes;
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        self.set(0);
    }
}

/// What one draw is of, which a draw's answer is matched to: the page and
/// the copy of the document and page colours it is drawn for, and, for a
/// tile, the width of the whole page at its scale and its place in the grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(in crate::pdf) enum JobKey {
    Preview {
        page: usize,
        generation: u64,
        dark: bool,
    },
    Tile {
        page: usize,
        generation: u64,
        dark: bool,
        full_width: u32,
        col: u32,
        row: u32,
    },
}

impl JobKey {
    pub(in crate::pdf) fn page(&self) -> usize {
        match self {
            Self::Preview { page, .. } | Self::Tile { page, .. } => *page,
        }
    }
}

/// A page's whole image at about 640 px on its long side.
pub(in crate::pdf) struct Preview {
    pub image: Arc<RenderImage>,
    pub generation: u64,
    pub dark: bool,
    pub used: u64,
}

impl Preview {
    pub(in crate::pdf) fn bytes(&self) -> usize {
        let size = self.image.size(0);
        size.width.0.max(0) as usize * size.height.0.max(0) as usize * 4
    }
}

/// One square of a page at the scale it is shown at: an image, or, for blank
/// paper and other single colours, only that colour.
pub(in crate::pdf) struct Tile {
    pub image: Option<Arc<RenderImage>>,
    /// BGRA, as drawn.
    pub solid: Option<[u8; 4]>,
    pub region: PixelRect,
    /// The width of the whole page at the scale this was drawn at.
    pub full_width: u32,
    pub generation: u64,
    pub dark: bool,
    pub used: u64,
    /// When it arrived, so a tile drawn later is painted over an older one
    /// of another scale left while a zoom settles.
    pub arrived: u64,
}

impl Tile {
    pub(in crate::pdf) fn bytes(&self) -> usize {
        if self.image.is_some() {
            self.region.w as usize * self.region.h as usize * 4
        } else {
            0
        }
    }
}

/// An image a viewer may let go of.
pub(in crate::pdf) struct Candidate {
    /// Its owner shows it on screen now.
    pub wanted: bool,
    pub preview: bool,
    pub used: u64,
    pub bytes: usize,
    pub id: usize,
}

/// The ids of the `candidates` to let go of to free `need` bytes: images
/// no viewer shows before those on screen, then tiles before previews, the
/// longest unused first. A preview is the fallback every
/// tile is drawn over, so it goes last.
pub(in crate::pdf) fn victims(mut candidates: Vec<Candidate>, need: usize) -> Vec<usize> {
    candidates.sort_by_key(|candidate| (candidate.wanted, candidate.preview, candidate.used));
    let mut freed = 0;
    let mut chosen = Vec::new();
    for candidate in candidates {
        if freed >= need {
            break;
        }
        freed += candidate.bytes;
        chosen.push(candidate.id);
    }
    chosen
}

/// A tile's place among its page's: the page's width at its scale, then
/// column and row.
pub(in crate::pdf) type TileSpot = (u32, u32, u32);

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(id: usize, preview: bool, used: u64, bytes: usize) -> Candidate {
        Candidate {
            wanted: false,
            preview,
            used,
            bytes,
            id,
        }
    }

    // Over the limit, the longest unused tile goes first, and no preview
    // goes while a tile is left; it stops once enough is freed.
    #[test]
    fn tiles_go_before_previews_and_the_oldest_first() {
        let held = vec![
            candidate(0, true, 1, 100),
            candidate(1, false, 9, 40),
            candidate(2, false, 3, 40),
            candidate(3, false, 5, 40),
        ];
        assert_eq!(victims(held, 70), vec![2, 3]);
        let previews_only = vec![candidate(0, true, 7, 100), candidate(1, true, 2, 100)];
        assert_eq!(victims(previews_only, 150), vec![1, 0]);
        assert!(victims(vec![candidate(0, false, 1, 10)], 0).is_empty());
    }

    // What a viewer shows on screen goes only when nothing else is left,
    // however old it is, and then tiles before previews as before.
    #[test]
    fn images_on_screen_go_last() {
        let mut shown_tile = candidate(0, false, 1, 40);
        shown_tile.wanted = true;
        let mut shown_preview = candidate(1, true, 2, 40);
        shown_preview.wanted = true;
        let held = vec![
            shown_tile,
            shown_preview,
            candidate(2, true, 9, 40),
            candidate(3, false, 8, 40),
        ];
        assert_eq!(victims(held, 160), vec![3, 2, 0, 1]);
    }

    // Each viewer's share adds to the total and goes with the viewer.
    #[test]
    fn viewers_share_one_total() {
        let before = cache_bytes();
        let (mut a, mut b) = (Held::default(), Held::default());
        a.set(1000);
        b.set(500);
        a.set(400);
        assert_eq!(cache_bytes(), before + 900);
        drop(a);
        assert_eq!(cache_bytes(), before + 500);
        drop(b);
        assert_eq!(cache_bytes(), before);
    }
}
