//! The page window: what each page holds of images, and the text of those
//! on screen.
//!
//! A page is shown as a **preview**, a whole-page image about 640 px on its
//! long side that does not change with the zoom, under **tiles**, 512 px
//! squares at the exact scale the page is shown at (`tile_plan.rs`). Each
//! frame, each move of the view and each load plan what the view wants, best
//! first (the previews and tiles on screen, then the previews a screen above
//! and below, then the tiles half a screen beyond), and hand the engine the
//! whole list in place of the last one; a draw for a place the view has left
//! is dropped, or cancelled if it is under way. While a zoom has not settled
//! only previews are asked for and the tiles held are stretched. Images are
//! counted against the process's one byte limit (`cache.rs`), and let go of,
//! from memory and from the GPU atlas, least recently used first, tiles
//! before previews.

use std::collections::{HashMap, HashSet};

use super::{
    cache::{
        CACHE_LIMIT_BYTES, Candidate, Held, JobKey, Preview, Tile, TileSpot, cache_bytes,
        eviction_floor, next_tick, raise_floor, victims,
    },
    tile_plan::{self, Area, Kind, PageBox, TILE, Want},
    *,
};
use crate::pdf::engine::{Lane, RenderedPage};

/// Pages around the screen that keep the text read for them.
const TEXT_KEEP_AROUND: usize = 2;

/// A page's images and text.
#[derive(Default)]
pub(in crate::pdf) struct PageSlot {
    pub preview: Option<Preview>,
    pub tiles: HashMap<TileSpot, Tile>,
    pub text: Option<Arc<PageText>>,
    /// The copy the text was read from, and a read under way.
    pub text_generation: u64,
    pub text_pending: Option<u64>,
    /// Reads of this page's text asked for so far. Only the newest read's
    /// answer is kept: an older one may predate the link names.
    pub text_reads: u64,
}

impl PageSlot {
    /// Let go of the page's images, from memory and from the GPU atlas.
    pub(in crate::pdf) fn release(&mut self, window: &mut Window) {
        if let Some(preview) = self.preview.take() {
            window.drop_image(preview.image).ok();
        }
        for (_, tile) in self.tiles.drain() {
            if let Some(image) = tile.image {
                window.drop_image(image).ok();
            }
        }
    }

    /// The same where there is no window, as a viewer goes.
    pub(in crate::pdf) fn release_app(&mut self, cx: &mut App) {
        if let Some(preview) = self.preview.take() {
            cx.drop_image(preview.image, None);
        }
        for (_, tile) in self.tiles.drain() {
            if let Some(image) = tile.image {
                cx.drop_image(image, None);
            }
        }
    }

    fn bytes(&self) -> usize {
        self.preview.as_ref().map_or(0, Preview::bytes)
            + self.tiles.values().map(Tile::bytes).sum::<usize>()
    }
}

/// What the engine has been asked to draw, and what the view last wanted.
#[derive(Default)]
pub(in crate::pdf) struct Drawing {
    /// Draws asked of the engine and not answered, each with the flag that
    /// stops it.
    pending: HashMap<JobKey, Arc<AtomicBool>>,
    /// The list last handed to the engine, to hand it a new one only when
    /// the want changed.
    submitted: Vec<JobKey>,
    /// Draws PDFium refused: not asked again for this copy.
    failed: HashSet<JobKey>,
    /// Everything the view wants now, which a limit never lets go of.
    wanted: HashSet<JobKey>,
    /// What is on screen, which `check_promoted` waits for.
    shown: Vec<JobKey>,
    /// Counts frames, for least-recently-used order, and arrivals, to paint a
    /// later tile over an earlier one.
    tick: u64,
    arrivals: u64,
    held: Held,
}

impl Drawing {
    /// Stop everything asked for, as the copy of the document it was asked
    /// of is gone.
    pub(in crate::pdf) fn cancel_all(&mut self) {
        for (_, cancel) in self.pending.drain() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.submitted.clear();
        self.failed.clear();
        self.shown.clear();
    }

    /// Whether any draw of `page` is asked for and not answered.
    pub(super) fn is_drawing(&self, page: usize) -> bool {
        self.pending.keys().any(|key| key.page() == page)
    }
}

/// What a live preview image is asked for: the page, the width of the whole
/// page it is drawn at, and its part when it is a tile's.
struct LiveAsk {
    page: usize,
    width_px: u32,
    size: (f32, f32),
    region: Option<PixelRect>,
}

/// What `tidy` needs to know of the view.
struct Settling<'a> {
    visible: &'a Range<usize>,
    near: &'a Range<usize>,
    settled: bool,
    /// Pages whose tiles on screen are not all drawn.
    incomplete: &'a HashSet<usize>,
    /// The width of each page holding tiles at the scale drawn now.
    widths: &'a HashMap<usize, u32>,
}

impl PdfView {
    /// Before each frame: follow a resize, find the page in view, ask for the
    /// images and text the pages on screen need, and let go of the rest.
    pub(in crate::pdf) fn prepare_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.autoscroll_frame(window, cx);
        self.place_notes(cx);
        self.retire_offer(cx);
        self.report_place(cx);
        let bounds = self.scroll.bounds();
        if bounds.size != self.viewport.size {
            let resized = self.viewport.size.width > px(0.);
            let (before, scroll) = (self.layout.clone(), self.scroll_offset());
            self.viewport = bounds;
            self.relayout();
            if self.fit.is_some() && resized {
                // A fitted page follows the panel's size and keeps the place
                // at the top of the view where it was, as PDF.js keeps its
                // location through a rescale.
                if before.len() > 0 && self.pending_scroll.is_none() {
                    let next = crate::pdf::layout::anchored_scroll(
                        &before,
                        &self.layout,
                        scroll,
                        (0., 0.),
                        self.viewport_size(),
                    );
                    self.set_scroll(next, cx);
                }
                self.settle(REFIT_SETTLE, cx);
            } else if !resized {
                self.render_scale = self.scale;
            }
            self.apply_pending_scroll(cx);
            self.scroll_to_mark(cx);
        } else {
            self.viewport = bounds;
        }
        self.sync_pages(window, cx);
    }

    /// Bring the pages up to the view: apply a place still waiting, find the
    /// page in view, and ask for the images and text of those near it.
    pub(in crate::pdf) fn sync_pages(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.layout.len() == 0 || self.viewport.size.height <= px(0.) {
            return;
        }
        self.apply_pending_scroll(cx);
        let dark = crate::pdf::dark::enabled();
        if dark != self.dark {
            self.dark = dark;
        }
        let (scroll_x, scroll_y) = self.scroll_offset();
        let (width, height) = self.viewport_size();
        let visible = self.layout.visible(scroll_y, height);
        let current = self
            .layout
            .current_page(scroll_y, height, self.current_page);
        if current != self.current_page {
            self.current_page = current;
            // A fitted page takes its scale from the page in view.
            if self.fit.is_some() {
                let scale = self.scale;
                self.relayout();
                if scale != self.scale {
                    self.settle(REFIT_SETTLE, cx);
                }
            }
        }
        self.draw_pages(visible, (scroll_x, scroll_y, width, height), window, cx);
    }

    /// Plan what the view wants, hand it to the engine, and let go of what
    /// no longer earns its place.
    fn draw_pages(
        &mut self,
        visible: Range<usize>,
        (scroll_x, scroll_y, width, height): (f32, f32, f32, f32),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(document) = &self.document else {
            return;
        };
        let generation = document.info.generation;
        let scale_factor = window.scale_factor();
        let (scale, dark) = (self.render_scale, self.dark);
        // Tiles are at the exact scale of pages that have stopped changing
        // size; a zoom under way stretches the tiles held.
        let settled = self.render_scale == self.scale;
        // The pages a screen above and below are previewed.
        let near = self.layout.visible(scroll_y - height, height * 3.);
        let sizes = &document.info.page_sizes;
        let full_of = |page: usize| {
            let (width_pt, height_pt) = sizes[page];
            tile_plan::full_size(width_pt, height_pt, scale, scale_factor)
        };
        let boxes: Vec<PageBox> = near
            .clone()
            .filter_map(|page| {
                let rect = self.layout.page(page)?;
                Some(PageBox {
                    page,
                    x: rect.x,
                    y: rect.y,
                    w: rect.w,
                    h: rect.h,
                    full: full_of(page),
                })
            })
            .collect();
        let view = Area {
            x0: scroll_x,
            y0: scroll_y,
            x1: scroll_x + width,
            y1: scroll_y + height,
        };
        let plan = tile_plan::plan(&boxes, &visible, view, settled);
        let key_of = |want: &Want| match want.kind {
            Kind::Preview => JobKey::Preview {
                page: want.page,
                generation,
                dark,
            },
            Kind::Tile { col, row } => JobKey::Tile {
                page: want.page,
                generation,
                dark,
                full_width: full_of(want.page).0,
                col,
                row,
            },
        };
        let on_screen: Vec<JobKey> = plan
            .visible_previews
            .iter()
            .chain(&plan.visible_tiles)
            .map(key_of)
            .collect();
        let missing_on_screen: Vec<JobKey> = on_screen
            .iter()
            .filter(|key| !self.has_image(key))
            .copied()
            .collect();
        // The tiles beyond the screen are asked for once the screen itself is
        // drawn, so a view that moves on first draws what it stops on.
        let mut asked: Vec<Want> = plan
            .visible_previews
            .iter()
            .chain(&plan.visible_tiles)
            .chain(&plan.near_previews)
            .copied()
            .collect();
        if missing_on_screen.is_empty() {
            asked.extend(plan.ahead_tiles.iter().copied());
        }
        let mut wanted: HashSet<JobKey> = asked.iter().map(key_of).collect();
        wanted.extend(plan.ahead_tiles.iter().map(key_of));
        let missing: Vec<JobKey> = asked
            .iter()
            .map(key_of)
            .filter(|key| !self.has_image(key) && !self.drawing.failed.contains(key))
            .collect();
        // Pages whose tiles on screen are not all drawn yet.
        let incomplete: HashSet<usize> = missing_on_screen.iter().map(JobKey::page).collect();
        let live_asks: Vec<LiveAsk> = if self.live.is_some() {
            asked
                .iter()
                .map(|want| {
                    let size = sizes[want.page];
                    match want.kind {
                        Kind::Preview => LiveAsk {
                            page: want.page,
                            width_px: tile_plan::preview_width(size.0, size.1),
                            size,
                            region: None,
                        },
                        Kind::Tile { col, row } => {
                            let full = full_of(want.page);
                            LiveAsk {
                                page: want.page,
                                width_px: full.0,
                                size,
                                region: Some(tile_plan::tile_region(full, col, row)),
                            }
                        }
                    }
                })
                .collect()
        } else {
            Vec::new()
        };
        let widths: HashMap<usize, u32> = (0..self.pages.len())
            .filter(|page| !self.pages[*page].tiles.is_empty())
            .map(|page| (page, full_of(page).0))
            .collect();
        for page in visible.clone() {
            let slot = &self.pages[page];
            let text_current = slot.text_generation == generation && slot.text.is_some();
            if !text_current && slot.text_pending != Some(generation) {
                self.read_text(page, generation, cx);
            }
        }
        let tick = next_tick();
        self.drawing.tick = tick;
        for key in &wanted {
            self.touch(key, tick);
        }
        self.drawing.wanted = wanted;
        self.drawing.shown = on_screen;
        self.tidy(
            &Settling {
                visible: &visible,
                near: &near,
                settled,
                incomplete: &incomplete,
                widths: &widths,
            },
            window,
        );
        self.submit(missing, window, cx);
        for ask in &live_asks {
            self.request_live_page(
                ask.page,
                ask.width_px,
                ask.size,
                dark,
                ask.region,
                window,
                cx,
            );
        }
        self.trim(window);
        self.sweep_live(&live_asks, window);
    }

    /// What is on screen as of the last frame, which a rebuild is promoted
    /// by once it is all drawn.
    pub(super) fn drawing_shown(&self) -> impl Iterator<Item = &JobKey> {
        self.drawing.shown.iter()
    }

    /// Whether the image `key` names is held.
    pub(super) fn has_image(&self, key: &JobKey) -> bool {
        match *key {
            JobKey::Preview {
                page,
                generation,
                dark,
            } => self
                .pages
                .get(page)
                .and_then(|slot| slot.preview.as_ref())
                .is_some_and(|preview| preview.generation == generation && preview.dark == dark),
            JobKey::Tile {
                page,
                generation,
                dark,
                full_width,
                col,
                row,
            } => self
                .pages
                .get(page)
                .and_then(|slot| slot.tiles.get(&(full_width, col, row)))
                .is_some_and(|tile| tile.generation == generation && tile.dark == dark),
        }
    }

    /// Mark the image `key` names as used now, for the order images are let
    /// go of in.
    fn touch(&mut self, key: &JobKey, tick: u64) {
        let Some(slot) = self.pages.get_mut(key.page()) else {
            return;
        };
        match *key {
            JobKey::Preview { .. } => {
                if let Some(preview) = &mut slot.preview {
                    preview.used = tick;
                }
            }
            JobKey::Tile {
                full_width,
                col,
                row,
                ..
            } => {
                if let Some(tile) = slot.tiles.get_mut(&(full_width, col, row)) {
                    tile.used = tick;
                }
            }
        }
    }

    /// Let go of what has no place: text far from the screen, images drawn in
    /// the other page colours once the new ones are there or not asked for,
    /// and, once a zoom or a rebuild has settled on a page, its tiles of the
    /// scale or the copy before.
    fn tidy(&mut self, now: &Settling, window: &mut Window) {
        let Some(generation) = self.document.as_ref().map(|d| d.info.generation) else {
            return;
        };
        let dark = self.dark;
        let text_kept = now.visible.start.saturating_sub(TEXT_KEEP_AROUND)
            ..(now.visible.end + TEXT_KEEP_AROUND).min(self.pages.len());
        for (page, slot) in self.pages.iter_mut().enumerate() {
            if !text_kept.contains(&page) {
                slot.text = None;
                slot.text_pending = None;
            }
            if !now.near.contains(&page)
                && slot
                    .preview
                    .as_ref()
                    .is_some_and(|preview| preview.dark != dark)
                && let Some(preview) = slot.preview.take()
            {
                window.drop_image(preview.image).ok();
            }
            let preview_current = slot.preview.as_ref().is_some_and(|p| p.dark == dark);
            let width = now.widths.get(&page).copied();
            // Under the screen a page's old tiles are only in the way once
            // the page is drawn anew there, or is out of sight.
            let covered =
                now.settled && (!now.visible.contains(&page) || !now.incomplete.contains(&page));
            slot.tiles.retain(|_, tile| {
                let wrong_colours =
                    tile.dark != dark && (!now.near.contains(&page) || preview_current);
                let old =
                    covered && (Some(tile.full_width) != width || tile.generation != generation);
                let keep = !(wrong_colours || old);
                if !keep && let Some(image) = tile.image.take() {
                    window.drop_image(image).ok();
                }
                keep
            });
        }
    }

    /// Ask the engine for `keys`, best first, in place of what it was asked
    /// for before, and stop what is no longer wanted.
    fn submit(&mut self, keys: Vec<JobKey>, window: &mut Window, cx: &mut Context<Self>) {
        let want: HashSet<JobKey> = keys.iter().copied().collect();
        self.drawing.pending.retain(|key, cancel| {
            let keep = want.contains(key);
            if !keep {
                cancel.store(true, Ordering::Relaxed);
            }
            keep
        });
        let kept: Vec<JobKey> = self
            .drawing
            .submitted
            .iter()
            .filter(|key| self.drawing.pending.contains_key(key))
            .copied()
            .collect();
        if kept == keys {
            return;
        }
        let (Ok(engine), Some(doc), Some(document)) =
            (self.engine.clone(), self.doc, &self.document)
        else {
            return;
        };
        let scale_factor = window.scale_factor();
        let mut requests = Vec::with_capacity(keys.len());
        for key in &keys {
            let cancel = self
                .drawing
                .pending
                .entry(*key)
                .or_insert_with(|| Arc::new(AtomicBool::new(false)))
                .clone();
            let (width_pt, height_pt) = document.info.page_sizes[key.page()];
            let (generation, dark, width_px, region) = match *key {
                JobKey::Preview {
                    generation, dark, ..
                } => (
                    generation,
                    dark,
                    tile_plan::preview_width(width_pt, height_pt),
                    None,
                ),
                JobKey::Tile {
                    generation,
                    dark,
                    full_width,
                    col,
                    row,
                    ..
                } => {
                    let full =
                        tile_plan::full_size(width_pt, height_pt, self.render_scale, scale_factor);
                    (
                        generation,
                        dark,
                        full_width,
                        Some(tile_plan::tile_region(full, col, row)),
                    )
                }
            };
            requests.push(RenderRequest {
                doc,
                generation,
                page: key.page(),
                width_px,
                region,
                dark,
                cancel,
            });
        }
        let receivers = engine.render_batch(doc, Lane::Screen, requests);
        self.drawing.submitted = keys.clone();
        for (key, receiver) in keys.into_iter().zip(receivers) {
            // A draw the engine is already on answers the receiver it was
            // first asked with.
            let Some(receiver) = receiver else {
                continue;
            };
            self.stats.renders += 1;
            cx.spawn_in(window, async move |this, cx| match receiver.await {
                Ok(Ok(rendered)) => {
                    this.update_in(cx, |this, window, cx| {
                        this.image_arrived(key, rendered, window, cx)
                    })
                    .ok();
                }
                Ok(Err(_)) => {
                    this.update(cx, |this, _| {
                        if this.drawing.pending.remove(&key).is_some() {
                            this.drawing.failed.insert(key);
                        }
                    })
                    .ok();
                }
                // The list it was in was replaced; the new one asks again for
                // what is still wanted.
                Err(_) => {}
            })
            .detach();
        }
    }

    /// A drawn image arrived: it replaces the page's old one, unless the view
    /// wants another by now.
    pub(in crate::pdf) fn image_arrived(
        &mut self,
        key: JobKey,
        rendered: RenderedPage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let RenderedPage { image, solid } = rendered;
        if self.drawing.pending.remove(&key).is_none() {
            window.drop_image(image).ok();
            return;
        }
        let Some(slot) = self.pages.get_mut(key.page()) else {
            window.drop_image(image).ok();
            return;
        };
        self.drawing.arrivals += 1;
        let (arrived, used) = (self.drawing.arrivals, self.drawing.tick);
        match key {
            JobKey::Preview {
                generation, dark, ..
            } => {
                let preview = Preview {
                    image,
                    generation,
                    dark,
                    used,
                };
                if let Some(old) = slot.preview.replace(preview) {
                    window.drop_image(old.image).ok();
                }
            }
            JobKey::Tile {
                generation,
                dark,
                full_width,
                col,
                row,
                ..
            } => {
                let size = image.size(0);
                let region = PixelRect {
                    x: col * TILE,
                    y: row * TILE,
                    w: size.width.0.max(1) as u32,
                    h: size.height.0.max(1) as u32,
                };
                // Blank paper is a colour: its image was never uploaded.
                let image = solid.is_none().then_some(image);
                let tile = Tile {
                    image,
                    solid,
                    region,
                    full_width,
                    generation,
                    dark,
                    used,
                    arrived,
                };
                if let Some(old) = slot.tiles.insert((full_width, col, row), tile)
                    && let Some(old) = old.image
                {
                    window.drop_image(old).ok();
                }
            }
        }
        self.trim(window);
        self.check_promoted(cx);
        cx.notify();
    }

    /// The bytes of images this viewer holds, the live preview's over them
    /// included.
    /// Count what this viewer holds now against the shared total, for a
    /// change that drops its pages outside `trim`.
    pub(in crate::pdf) fn recount(&mut self) {
        self.drawing.held.set(self.cache_total());
    }

    fn cache_total(&self) -> usize {
        self.pages.iter().map(PageSlot::bytes).sum::<usize>()
            + self.live.as_ref().map_or(0, |layer| layer.bytes())
    }

    /// Count this viewer's images against the limit all viewers share, and,
    /// over it, let go of the ones it does not want on screen, tiles before
    /// previews and the longest unused first.
    pub(in crate::pdf) fn trim(&mut self, window: &mut Window) {
        loop {
            self.drawing.held.set(self.cache_total());
            let held = cache_bytes();
            if held <= CACHE_LIMIT_BYTES {
                return;
            }
            let mut candidates = Vec::new();
            let mut places: Vec<(usize, Option<TileSpot>, u64)> = Vec::new();
            for (page, slot) in self.pages.iter().enumerate() {
                if let Some(preview) = &slot.preview {
                    let key = JobKey::Preview {
                        page,
                        generation: preview.generation,
                        dark: preview.dark,
                    };
                    if !self.drawing.wanted.contains(&key) {
                        candidates.push(Candidate {
                            preview: true,
                            used: preview.used,
                            bytes: preview.bytes(),
                            id: places.len(),
                        });
                        places.push((page, None, preview.used));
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
                    if tile.bytes() > 0 && !self.drawing.wanted.contains(&key) {
                        candidates.push(Candidate {
                            preview: false,
                            used: tile.used,
                            bytes: tile.bytes(),
                            id: places.len(),
                        });
                        places.push((page, Some(*spot), tile.used));
                    }
                }
            }
            let chosen = victims(candidates, held - CACHE_LIMIT_BYTES, eviction_floor());
            if chosen.is_empty() {
                return;
            }
            for id in chosen {
                let (page, spot, used) = places[id];
                raise_floor(used);
                self.release_image(page, spot, window);
            }
        }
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

    /// Let go of live preview images whose page image is gone and that are
    /// not asked for.
    fn sweep_live(&mut self, asks: &[LiveAsk], window: &mut Window) {
        let Some(layer) = &mut self.live else {
            return;
        };
        let mut pages: HashSet<usize> = HashSet::new();
        let mut tiles: HashSet<(usize, PixelRect, u32)> = HashSet::new();
        for ask in asks {
            match ask.region {
                None => {
                    pages.insert(ask.page);
                }
                Some(region) => {
                    tiles.insert((ask.page, region, ask.width_px));
                }
            }
        }
        for (page, slot) in self.pages.iter().enumerate() {
            if slot.preview.is_some() {
                pages.insert(page);
            }
            for tile in slot.tiles.values() {
                tiles.insert((page, tile.region, tile.full_width));
            }
        }
        layer.sweep(&pages, &tiles, window);
    }

    pub(super) fn read_text(&mut self, page: usize, generation: u64, cx: &mut Context<Self>) {
        let (Ok(engine), Some(doc)) = (self.engine.clone(), self.doc) else {
            return;
        };
        let slot = &mut self.pages[page];
        slot.text_pending = Some(generation);
        slot.text_reads += 1;
        let read = slot.text_reads;
        let reading = engine.text(doc, generation, page);
        cx.spawn(async move |this, cx| {
            let Ok(Ok(text)) = reading.await else {
                return;
            };
            this.update(cx, |this, cx| {
                let Some(slot) = this.pages.get_mut(page) else {
                    return;
                };
                if slot.text_pending != Some(generation) || slot.text_reads != read {
                    return;
                }
                slot.text_pending = None;
                slot.text = Some(text);
                slot.text_generation = generation;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub fn visible_pages(&self) -> Range<usize> {
        let (_, scroll_y) = self.scroll_offset();
        self.layout.visible(scroll_y, self.viewport_size().1)
    }

    pub fn dark_pages(&self) -> bool {
        self.dark
    }

    /// The spread `page` is on, as its first page and one past its last, of
    /// the pages laid out: a scenario's look at the pairing in the two-page
    /// modes.
    pub fn spread_of_page(&self, page: usize) -> Option<(usize, usize)> {
        self.layout
            .spread_at(page)
            .map(|pages| (pages.start, pages.end))
    }

    /// Where page `page` sits on the sheet (`x`, `y`, width, height), for a
    /// scenario checking the layout: a spread's pages share a row, and the
    /// single column's pages share a left edge.
    pub fn page_box(&self, page: usize) -> Option<(f32, f32, f32, f32)> {
        self.layout
            .page(page)
            .map(|rect| (rect.x, rect.y, rect.w, rect.h))
    }

    /// The links of page `page`, once its text has been read.
    pub fn links(&self, page: usize) -> Option<Vec<crate::pdf::text::Link>> {
        Some(self.pages.get(page)?.text.as_ref()?.links.clone())
    }

    /// The text of page `page`, once it has been read.
    pub fn page_text(&self, page: usize) -> Option<Arc<PageText>> {
        self.pages.get(page)?.text.clone()
    }
}
