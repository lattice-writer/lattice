//! PDFium on a thread of its own. PDFium is not thread-safe and its document
//! handles are not `Send`, so one worker owns the library and every open
//! document, and the viewers talk to it through a queue.
//!
//! One worker serves every viewer in the process (the live PDF, the other
//! root documents' tabs, the separate window, every main window): PDFium
//! is initialised once per process, as pdfium-render allows. Its queue has
//! two lanes. Opening a document, drawing a page and reading a page's text
//! go first; a search reads the pages it has not
//! read yet one at a time behind them, so drawing what is on screen never
//! waits for a long document's search. A draw whose page left the screen
//! before its turn is skipped.
//!
//! The worker keeps the last few pages it loaded for each document
//! (`MAX_CACHED_PAGES`), so drawing a page again, reading its text or
//! drawing the part of it that is on screen does not parse its content
//! again. This is the display list of other viewers: PDFium parses a page's
//! content stream once, when the page is loaded.

use std::{
    collections::{HashMap, VecDeque},
    io::Cursor,
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
};

use anyhow::{Context as _, Result, anyhow};
use futures::channel::oneshot;
use gpui::{App, Global, RenderImage, SharedString};
use pdfium_render::prelude::*;
use smallvec::smallvec;

mod page_cache;
mod page_space;

use page_cache::PageCache;
use page_space::PageSpace;

use super::{
    find::{FindOptions, Match, find_in_page},
    named_links::{self, NamedLink},
    text::{Link, LinkTarget, PageText, TextChar},
};

/// A document the worker holds for one viewer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DocId(u64);

/// What a viewer needs to lay out a document before any page is drawn.
#[derive(Clone, Debug)]
pub struct DocumentInfo {
    /// Bumped on every open, so a draw asked of an older copy of the file
    /// can be told apart from one of the current copy.
    pub generation: u64,
    /// Page sizes in PDF points.
    pub page_sizes: Vec<(f32, f32)>,
}

/// A part of a page drawn at `width_px` device pixels across: the whole
/// page, or the rectangle `region` of it (device pixels from its top-left
/// corner) when the whole page at that size would be too large to hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PixelRect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

pub struct RenderRequest {
    pub doc: DocId,
    pub generation: u64,
    pub page: usize,
    pub width_px: u32,
    pub region: Option<PixelRect>,
    pub dark: bool,
    /// Set by the viewer when the page leaves the screen before its turn.
    pub cancel: Arc<AtomicBool>,
}

pub struct RenderedPage {
    pub image: Arc<RenderImage>,
}

enum Request {
    Open {
        doc: DocId,
        bytes: Arc<[u8]>,
        names: HashMap<usize, Vec<NamedLink>>,
        reply: oneshot::Sender<Result<DocumentInfo>>,
    },
    Names {
        doc: DocId,
        generation: u64,
        names: HashMap<usize, Vec<NamedLink>>,
    },
    Close {
        doc: DocId,
    },
    Render {
        request: RenderRequest,
        reply: oneshot::Sender<Result<RenderedPage>>,
    },
    Text {
        doc: DocId,
        generation: u64,
        page: usize,
        reply: oneshot::Sender<Result<Arc<PageText>>>,
    },
}

/// A search under way: the pages read so far, one more each turn.
struct FindJob {
    doc: DocId,
    generation: u64,
    query: String,
    options: FindOptions,
    next_page: usize,
    matches: Vec<Match>,
    reply: oneshot::Sender<Result<Vec<Match>>>,
}

#[derive(Default)]
struct Queue {
    requests: VecDeque<Request>,
    finds: VecDeque<FindJob>,
    stopped: bool,
}

pub struct PdfEngine {
    queue: Arc<(Mutex<Queue>, Condvar)>,
    next_doc: AtomicU64,
    pub library: PathBuf,
}

struct EngineGlobal(Result<Arc<PdfEngine>, SharedString>);

impl Global for EngineGlobal {}

impl PdfEngine {
    /// The process's worker, started on first use.
    pub fn global(cx: &mut App) -> Result<Arc<PdfEngine>, SharedString> {
        if !cx.has_global::<EngineGlobal>() {
            let engine = PdfEngine::start()
                .map(Arc::new)
                .map_err(|error| SharedString::from(format!("{error:#}")));
            match &engine {
                Ok(engine) => log::info!("PDFium loaded from {}", engine.library.display()),
                Err(error) => log::warn!("{error}"),
            }
            cx.set_global(EngineGlobal(engine));
        }
        cx.global::<EngineGlobal>().0.clone()
    }

    /// Load PDFium and start its worker.
    fn start() -> Result<Self> {
        let library = find_library().ok_or_else(|| {
            anyhow!(
                "PDFium was not found. Run script/fetch-pdfium (macOS, Linux) or script/fetch-pdfium.ps1 (Windows), or set PDFIUM_LIBRARY_PATH."
            )
        })?;
        let bindings = Pdfium::bind_to_library(&library)
            .with_context(|| format!("loading {}", library.display()))?;
        let queue: Arc<(Mutex<Queue>, Condvar)> = Arc::default();
        thread::Builder::new().name("pdfium".into()).spawn({
            let queue = queue.clone();
            move || worker(Pdfium::new(bindings), &queue)
        })?;
        Ok(Self {
            queue,
            next_doc: AtomicU64::new(1),
            library,
        })
    }

    pub fn new_document(&self) -> DocId {
        DocId(self.next_doc.fetch_add(1, Ordering::Relaxed))
    }

    fn push(&self, request: Request) {
        let (queue, ready) = &*self.queue;
        if let Ok(mut queue) = queue.lock() {
            queue.requests.push_back(request);
            ready.notify_one();
        }
    }

    /// Show `bytes` as `doc`, in place of what it showed before. The worker
    /// reads from the shared bytes; it does not copy them.
    pub fn open(
        &self,
        doc: DocId,
        bytes: impl Into<Arc<[u8]>>,
    ) -> oneshot::Receiver<Result<DocumentInfo>> {
        self.open_named(doc, bytes, HashMap::new())
    }

    /// [`Self::open`], with each page's links to named destinations
    /// (`named_links::analyse`, done off this worker), whose names the pages'
    /// links then carry.
    pub(super) fn open_named(
        &self,
        doc: DocId,
        bytes: impl Into<Arc<[u8]>>,
        names: HashMap<usize, Vec<NamedLink>>,
    ) -> oneshot::Receiver<Result<DocumentInfo>> {
        let (reply, receiver) = oneshot::channel();
        self.push(Request::Open {
            doc,
            bytes: bytes.into(),
            names,
            reply,
        });
        receiver
    }

    /// The link names of the document opened as `generation`, read after it
    /// opened: the pages' links, those already read included, carry them from
    /// now on. A page text asked for before this has to be asked for again to
    /// carry them.
    pub(super) fn set_names(
        &self,
        doc: DocId,
        generation: u64,
        names: HashMap<usize, Vec<NamedLink>>,
    ) {
        self.push(Request::Names {
            doc,
            generation,
            names,
        });
    }

    /// Let `doc` go, with its pages' text.
    pub fn close(&self, doc: DocId) {
        let (queue, ready) = &*self.queue;
        if let Ok(mut queue) = queue.lock() {
            queue.finds.retain(|job| job.doc != doc);
            queue.requests.push_back(Request::Close { doc });
            ready.notify_one();
        }
    }

    pub fn render(&self, request: RenderRequest) -> oneshot::Receiver<Result<RenderedPage>> {
        let (reply, receiver) = oneshot::channel();
        self.push(Request::Render { request, reply });
        receiver
    }

    /// A page's characters with their boxes, and its links.
    pub fn text(
        &self,
        doc: DocId,
        generation: u64,
        page: usize,
    ) -> oneshot::Receiver<Result<Arc<PageText>>> {
        let (reply, receiver) = oneshot::channel();
        self.push(Request::Text {
            doc,
            generation,
            page,
            reply,
        });
        receiver
    }

    /// Every match of `query` in `doc`, in page order. A search asked of
    /// the same document before this one ends unanswered.
    pub fn find(
        &self,
        doc: DocId,
        generation: u64,
        query: String,
        options: FindOptions,
    ) -> oneshot::Receiver<Result<Vec<Match>>> {
        let (reply, receiver) = oneshot::channel();
        let (queue, ready) = &*self.queue;
        if let Ok(mut queue) = queue.lock() {
            queue.finds.retain(|job| job.doc != doc);
            queue.finds.push_back(FindJob {
                doc,
                generation,
                query,
                options,
                next_page: 0,
                matches: Vec::new(),
                reply,
            });
            ready.notify_one();
        }
        receiver
    }
}

impl Drop for PdfEngine {
    fn drop(&mut self) {
        let (queue, ready) = &*self.queue;
        if let Ok(mut queue) = queue.lock() {
            queue.stopped = true;
            ready.notify_one();
        }
    }
}

enum Work {
    Request(Request),
    Find(FindJob),
}

fn next_work(queue: &(Mutex<Queue>, Condvar)) -> Option<Work> {
    let (lock, ready) = queue;
    let mut queue = lock.lock().ok()?;
    loop {
        if queue.stopped {
            return None;
        }
        if let Some(request) = queue.requests.pop_front() {
            return Some(Work::Request(request));
        }
        if let Some(job) = queue.finds.pop_front() {
            return Some(Work::Find(job));
        }
        queue = ready.wait(queue).ok()?;
    }
}

struct Open {
    generation: u64,
    /// Declared before `document`, which drops its fields in order: PDFium
    /// closes a page against its document, so the pages go first.
    pages: PageCache,
    document: PdfDocument<'static>,
    texts: HashMap<usize, Arc<PageText>>,
    /// Each text's links' rectangles in user space, in the order of the
    /// text's links, to give them names that arrive after the text.
    link_rects: HashMap<usize, Vec<[f32; 4]>>,
    /// Each page's links to named destinations, by their rectangles.
    names: HashMap<usize, Vec<NamedLink>>,
}

impl Open {
    fn set_names(&mut self, names: HashMap<usize, Vec<NamedLink>>) {
        self.names = names;
        for (index, text) in &mut self.texts {
            let Some(rects) = self.link_rects.get(index) else {
                continue;
            };
            let text = Arc::make_mut(text);
            for (link, raw) in text.links.iter_mut().zip(rects) {
                link.name = link_name(&self.names, *index, *raw);
            }
        }
    }
}

/// The destination name of the link on page `index` whose rectangle (user
/// space) is `raw`.
fn link_name(
    names: &HashMap<usize, Vec<NamedLink>>,
    index: usize,
    raw: [f32; 4],
) -> Option<String> {
    names
        .get(&index)?
        .iter()
        .find(|named| named_links::same_rect(&named.rect, raw))
        .map(|named| named.name.clone())
}

fn worker(pdfium: Pdfium, queue: &(Mutex<Queue>, Condvar)) {
    // The documents borrow the library; both live for the worker's lifetime.
    let pdfium: &'static Pdfium = Box::leak(Box::new(pdfium));
    let mut documents: HashMap<DocId, Open> = HashMap::new();
    let mut generation = 0;

    while let Some(work) = next_work(queue) {
        match work {
            Work::Request(Request::Open {
                doc,
                bytes,
                names,
                reply,
            }) => {
                if reply.is_canceled() {
                    continue;
                }
                generation += 1;
                // PDFium reads the shared bytes through a reader: the
                // memory loaders want the buffer to live as long as the
                // document, which the reader owns by holding an `Arc` of it.
                let result = pdfium
                    .load_pdf_from_reader(Cursor::new(bytes), None)
                    .map_err(|error| anyhow!("{error}"))
                    .map(|document| {
                        // The sizes come from the page tree: PDFium loads no
                        // page, so it parses no content stream, for them.
                        let pages = document.pages();
                        let page_sizes = (0..pages.len())
                            .map(|index| {
                                pages
                                    .page_size(index)
                                    .map(|size| (size.right().value, size.top().value))
                                    .unwrap_or((612., 792.))
                            })
                            .collect();
                        documents.insert(
                            doc,
                            Open {
                                generation,
                                pages: PageCache::default(),
                                document,
                                texts: HashMap::new(),
                                link_rects: HashMap::new(),
                                names,
                            },
                        );
                        DocumentInfo {
                            generation,
                            page_sizes,
                        }
                    });
                let _ = reply.send(result);
            }
            Work::Request(Request::Names {
                doc,
                generation,
                names,
            }) => {
                if let Some(open) = documents
                    .get_mut(&doc)
                    .filter(|open| open.generation == generation)
                {
                    open.set_names(names);
                }
            }
            Work::Request(Request::Close { doc }) => {
                documents.remove(&doc);
            }
            Work::Request(Request::Render { request, reply }) => {
                if request.cancel.load(Ordering::Relaxed) {
                    continue;
                }
                let result = match documents.get_mut(&request.doc) {
                    Some(open) if open.generation == request.generation => {
                        render_page(open, &request).map(|image| RenderedPage { image })
                    }
                    _ => Err(anyhow!("stale render request")),
                };
                let _ = reply.send(result);
            }
            Work::Request(Request::Text {
                doc,
                generation,
                page,
                reply,
            }) => {
                let result = match documents.get_mut(&doc) {
                    Some(open) if open.generation == generation => page_text(open, page, true),
                    _ => Err(anyhow!("stale text request")),
                };
                let _ = reply.send(result);
            }
            Work::Find(mut job) => {
                let Some(open) = documents
                    .get_mut(&job.doc)
                    .filter(|open| open.generation == job.generation)
                else {
                    let _ = job.reply.send(Err(anyhow!("stale search")));
                    continue;
                };
                let count = open.document.pages().len() as usize;
                if job.next_page < count {
                    if let Ok(text) = page_text(open, job.next_page, false) {
                        job.matches.extend(
                            find_in_page(&text, &job.query, job.options)
                                .into_iter()
                                .map(|chars| Match {
                                    page: job.next_page,
                                    boxes: text.highlight(chars.clone()),
                                    chars,
                                }),
                        );
                    }
                    job.next_page += 1;
                }
                if job.next_page >= count {
                    let _ = job.reply.send(Ok(job.matches));
                } else if !job.reply.is_canceled() {
                    // Back of its lane: a newer search for the same document
                    // replaced it meanwhile only if it is no longer queued.
                    let (lock, _) = queue;
                    if let Ok(mut queue) = lock.lock()
                        && !queue.finds.iter().any(|other| other.doc == job.doc)
                    {
                        queue.finds.push_back(job);
                    }
                }
            }
        }
    }
}

/// Draw a page, or the part of it the request names, into an image GPUI can
/// upload: PDFium's bitmaps are BGRA, which is the byte order GPUI uploads
/// (and the order every reader of these images, the dark filter, the live
/// preview's fallback pages and figures, takes them in).
fn render_page(open: &mut Open, request: &RenderRequest) -> Result<Arc<RenderImage>> {
    let page = open.pages.get(&open.document, request.page)?;
    let config = PdfRenderConfig::new()
        .set_target_width(request.width_px as Pixels)
        .render_form_data(true)
        .render_annotations(true)
        // pdfium-render asks PDFium for RGBA by default
        // (`FPDF_REVERSE_BYTE_ORDER`), for its `image` conversions; uploaded
        // as BGRA that swaps red and blue, so a red figure showed blue.
        .set_reverse_byte_order(false);
    let (width, height, mut bytes) = match request.region {
        None => {
            let bitmap = page
                .render_with_config(&config)
                .map_err(|error| anyhow!("rendering: {error}"))?;
            (
                bitmap.width() as u32,
                bitmap.height() as u32,
                bitmap.as_raw_bytes(),
            )
        }
        Some(region) => {
            let mut bitmap = PdfBitmap::empty(
                region.w as Pixels,
                region.h as Pixels,
                PdfBitmapFormat::BGRA,
            )
            .map_err(|error| anyhow!("a bitmap for page {}: {error}", request.page))?;
            let config = config.set_origin(-(region.x as Pixels), -(region.y as Pixels));
            page.render_into_bitmap_with_config(&mut bitmap, &config)
                .map_err(|error| anyhow!("rendering: {error}"))?;
            (region.w, region.h, bitmap.as_raw_bytes())
        }
    };
    if request.dark {
        super::dark::darken_bgra(&mut bytes);
    }
    let buffer = image::RgbaImage::from_raw(width, height, bytes)
        .ok_or_else(|| anyhow!("PDFium returned a short bitmap"))?;
    Ok(Arc::new(RenderImage::new(smallvec![image::Frame::new(
        buffer
    )])))
}

/// A page's text and links, read once per document copy. `keep_page` says
/// whether the page it loads joins the document's loaded pages: a search
/// reads every page once and would push out those on screen.
fn page_text(open: &mut Open, index: usize, keep_page: bool) -> Result<Arc<PageText>> {
    if let Some(text) = open.texts.get(&index) {
        return Ok(text.clone());
    }
    let fresh;
    let page = if keep_page {
        open.pages.get(&open.document, index)?
    } else if let Some(page) = open.pages.peek(index) {
        page
    } else {
        fresh = open
            .document
            .pages()
            .get(index as PdfPageIndex)
            .map_err(|error| anyhow!("page {index}: {error}"))?;
        &fresh
    };
    let on_page = PageSpace::of(page);
    let flip = |rect: PdfRect| {
        let (x0, y0) = on_page.to_view(rect.left().value, rect.top().value);
        let (x1, y1) = on_page.to_view(rect.right().value, rect.bottom().value);
        (x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1))
    };
    let mut chars = Vec::new();
    if let Ok(text) = page.text() {
        for ch in text.chars().iter() {
            let Some(unicode) = ch.unicode_char() else {
                continue;
            };
            let generated = ch.is_generated().unwrap_or(false);
            let (x0, y0, x1, y1) = ch
                .loose_bounds()
                .ok()
                .filter(|_| !matches!(unicode, '\r' | '\n'))
                .map(flip)
                .unwrap_or_default();
            chars.push(TextChar {
                ch: unicode,
                x0,
                y0,
                x1,
                y1,
                generated,
            });
        }
    }
    let pages = open.document.pages();
    let mut links = Vec::new();
    let mut link_rects = Vec::new();
    for link in page.links().iter() {
        let Ok(rect) = link.rect() else {
            continue;
        };
        // Where a destination points: its page, and the point the link names
        // to bring to the top of the view, from the page's top-left corner.
        let place = |destination: PdfDestination| {
            let page = destination.page_index().ok()? as usize;
            let target = pages
                .get(page as PdfPageIndex)
                .map(|page| PageSpace::of(&page))
                .unwrap_or(on_page);
            let (x, y) = match destination.view_settings().ok()? {
                PdfDestinationViewSettings::SpecificCoordinatesAndZoom(x, y, _) => {
                    (x.map(|x| x.value), y.map(|y| y.value))
                }
                PdfDestinationViewSettings::FitPageHorizontallyToWindow(y)
                | PdfDestinationViewSettings::FitBoundsHorizontallyToWindow(y) => {
                    (None, y.map(|y| y.value))
                }
                _ => (None, None),
            };
            let (x, y) = target.point_to_view(x, y);
            Some(LinkTarget::Page { page, x, y })
        };
        let target = link.destination().and_then(place).or_else(|| {
            let action = link.action()?;
            if let Some(local) = action.as_local_destination_action() {
                return local.destination().ok().and_then(place);
            }
            let uri = action.as_uri_action()?.uri().ok()?;
            super::text::openable_uri(&uri).then_some(LinkTarget::Uri(uri))
        });
        let Some(target) = target else {
            continue;
        };
        let raw = [
            rect.left().value,
            rect.bottom().value,
            rect.right().value,
            rect.top().value,
        ];
        let name = link_name(&open.names, index, raw);
        link_rects.push(raw);
        let (x0, y0, x1, y1) = flip(rect);
        links.push(Link {
            x0,
            y0,
            x1,
            y1,
            target,
            name,
        });
    }
    let text = Arc::new(PageText { chars, links });
    open.texts.insert(index, text.clone());
    open.link_rects.insert(index, link_rects);
    Ok(text)
}

/// `PDFIUM_LIBRARY_PATH` (the library or its folder), then beside the
/// executable (and `../Frameworks` in a macOS bundle), then the copy
/// `script/fetch-pdfium` puts in `vendor/pdfium`.
fn find_library() -> Option<PathBuf> {
    let name = Pdfium::pdfium_platform_library_name();
    let mut candidates = Vec::new();
    if let Some(path) = std::env::var_os("PDFIUM_LIBRARY_PATH").map(PathBuf::from) {
        if path.is_dir() {
            candidates.push(path.join(&name));
        } else {
            candidates.push(path);
        }
    }
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
    {
        candidates.push(dir.join(&name));
        candidates.push(dir.join("../Frameworks").join(&name));
    }
    let vendor = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vendor/pdfium");
    let platform = if cfg!(target_os = "windows") {
        "win-x64/bin"
    } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        "linux-arm64/lib"
    } else if cfg!(target_os = "linux") {
        "linux-x64/lib"
    } else if cfg!(target_arch = "aarch64") {
        "mac-arm64/lib"
    } else {
        "mac-x64/lib"
    };
    candidates.push(vendor.join(platform).join(&name));
    candidates.into_iter().find(|path| path.is_file())
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::{Arc, OnceLock};

    use super::{PdfEngine, PixelRect, RenderRequest};

    /// One engine for every test of the crate: PDFium binds once per process,
    /// so two tests starting their own engines at once fail the later one
    /// with `PdfiumLibraryBindingsAlreadyInitialized` while the first one's
    /// worker still holds the bindings.
    pub(crate) fn engine() -> &'static Arc<PdfEngine> {
        static ENGINE: OnceLock<Arc<PdfEngine>> = OnceLock::new();
        ENGINE.get_or_init(|| Arc::new(PdfEngine::start().expect("PDFium (script/fetch-pdfium)")))
    }

    /// A 100 × 100 pt page, its left half pure red and its right half
    /// sRGB (204, 102, 51), with an exact cross-reference table.
    fn two_colour_pdf() -> Vec<u8> {
        let content = "1 0 0 rg 0 0 50 100 re f 0.8 0.4 0.2 rg 50 0 50 100 re f";
        let objects = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] /Contents 4 0 R >>".to_string(),
            format!(
                "<< /Length {} >>\nstream\n{content}\nendstream",
                content.len() + 1
            ),
        ];
        assemble(&objects)
    }

    /// A file of `objects` (object 1 the catalog) with an exact
    /// cross-reference table.
    fn assemble(objects: &[String]) -> Vec<u8> {
        let mut pdf = b"%PDF-1.4\n".to_vec();
        let mut offsets = Vec::new();
        for (ix, object) in objects.iter().enumerate() {
            offsets.push(pdf.len());
            pdf.extend(format!("{} 0 obj\n{object}\nendobj\n", ix + 1).bytes());
        }
        let xref = pdf.len();
        pdf.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).bytes());
        for offset in offsets {
            pdf.extend(format!("{offset:010} 00000 n \n").bytes());
        }
        pdf.extend(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
                objects.len() + 1
            )
            .bytes(),
        );
        pdf
    }

    /// The BGRA pixel at `(x, y)` of the page drawn 100 px across, whole or
    /// through a region, light or dark.
    fn pixel(engine: &PdfEngine, region: bool, dark: bool, x: u32, y: u32) -> [u8; 4] {
        let doc = engine.new_document();
        let info = futures::executor::block_on(engine.open(doc, two_colour_pdf()))
            .unwrap()
            .unwrap();
        let rendered = futures::executor::block_on(engine.render(RenderRequest {
            doc,
            generation: info.generation,
            page: 0,
            width_px: 100,
            region: region.then_some(PixelRect {
                x: 0,
                y: 0,
                w: 100,
                h: 100,
            }),
            dark,
            cancel: Default::default(),
        }))
        .unwrap()
        .unwrap();
        engine.close(doc);
        let size = rendered.image.size(0);
        assert_eq!((size.width.0, size.height.0), (100, 100));
        let bytes = rendered.image.as_bytes(0).unwrap();
        let ix = ((y * 100 + x) * 4) as usize;
        bytes[ix..ix + 4].try_into().unwrap()
    }

    // The page sizes the viewer lays out are the pages as shown, turned by
    // `/Rotate` and cut to the crop box, in points.
    #[test]
    fn page_sizes_are_the_pages_as_shown() {
        let engine = engine();
        let pdf = assemble(&[
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            "<< /Type /Pages /Kids [3 0 R 4 0 R 5 0 R] /Count 3 >>".to_string(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] >>".to_string(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Rotate 90 >>".to_string(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /CropBox [10 20 110 140] >>"
                .to_string(),
        ]);
        let doc = engine.new_document();
        let info = futures::executor::block_on(engine.open(doc, pdf))
            .unwrap()
            .unwrap();
        engine.close(doc);
        assert_eq!(
            info.page_sizes,
            vec![(200., 100.), (100., 200.), (100., 120.)]
        );
    }

    // Names read after the file opened reach links whose text was read
    // before them.
    #[test]
    fn link_names_that_arrive_late_reach_the_text_already_read() {
        let engine = engine();
        let doc = engine.new_document();
        let pdf = crate::pdf::named_links::tests::linked_pdf();
        let names = crate::pdf::named_links::read(&pdf);
        let info = futures::executor::block_on(engine.open(doc, pdf))
            .unwrap()
            .unwrap();
        let before = futures::executor::block_on(engine.text(doc, info.generation, 0))
            .unwrap()
            .unwrap();
        assert!(before.links.iter().all(|link| link.name.is_none()));
        engine.set_names(doc, info.generation, names);
        let after = futures::executor::block_on(engine.text(doc, info.generation, 0))
            .unwrap()
            .unwrap();
        let named: Vec<Option<&str>> = after
            .links
            .iter()
            .map(|link| link.name.as_deref())
            .collect();
        assert!(named.contains(&Some("cite.knuth1984")), "{named:?}");
        assert!(named.contains(&Some("cite.0@lamport1994")), "{named:?}");
        engine.close(doc);
    }

    // GPUI uploads images as BGRA, so a page's red must reach it as
    // B = 0, G = 0, R = 255, whether it is drawn whole or a region at a time.
    #[test]
    fn page_images_reach_gpui_as_bgra_in_light_and_dark() {
        let engine = engine();
        for region in [false, true] {
            assert_eq!(pixel(engine, region, false, 25, 50), [0, 0, 255, 255]);
            assert_eq!(pixel(engine, region, false, 75, 50), [51, 102, 204, 255]);
            // Dark pages: the CSS filter of the Tauri app, applied in RGB.
            let [r, g, b] =
                super::super::dark::filter([1., 0., 0.]).map(|c| (c * 255.).round() as u8);
            assert_eq!(pixel(engine, region, true, 25, 50), [b, g, r, 255]);
        }
    }

    #[test]
    fn citation_links_keep_the_names_pdfium_resolves_away() {
        let engine = engine();
        let doc = engine.new_document();
        let pdf = crate::pdf::named_links::tests::linked_pdf();
        let names = crate::pdf::named_links::read(&pdf);
        let info = futures::executor::block_on(engine.open_named(doc, pdf, names))
            .unwrap()
            .unwrap();
        let text = futures::executor::block_on(engine.text(doc, info.generation, 0))
            .unwrap()
            .unwrap();
        let names: Vec<Option<&str>> = text.links.iter().map(|link| link.name.as_deref()).collect();
        // The web address is a link PDFium keeps, with no name; the two
        // citations name theirs, wherever their rectangles' corners start.
        assert!(names.contains(&Some("cite.knuth1984")), "{names:?}");
        assert!(names.contains(&Some("cite.0@lamport1994")), "{names:?}");
        let knuth = text
            .links
            .iter()
            .find(|link| link.name.as_deref() == Some("cite.knuth1984"))
            .unwrap();
        // Its box from the page's top-left corner: 200 - 162 down.
        assert_eq!(
            (knuth.x0, knuth.y0, knuth.x1, knuth.y1),
            (20., 38., 40., 50.)
        );
        engine.close(doc);
    }
}
