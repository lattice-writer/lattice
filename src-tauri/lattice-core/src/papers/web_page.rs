//! A web page's own HTML read as Markdown.
//!
//! The scraping service's Markdown glues a formula's drawing, its MathML and
//! its TeX into one run and drops footnotes into the middle of sentences, so
//! the page's HTML is read here instead, by fixed rules.
//!
//! Only tags written by this module reach the output: every `<` of the page's
//! own text is escaped, because the reader renders Markdown's inline HTML.

mod article;
mod blocks;
mod code;
mod config;
mod inline;
mod math;
mod mathml;
#[cfg(test)]
mod page_tests;
mod prepare;
mod refs;
mod stream;
#[cfg(test)]
mod structure_tests;
mod table;
#[cfg(test)]
mod tests;
mod tex;
mod text;

use ego_tree::NodeId;
use scraper::{ElementRef, Html};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use url::Url;

/// A regular expression compiled once.
macro_rules! regex {
    ($pattern:expr) => {{
        static REGEX: std::sync::LazyLock<regex::Regex> =
            std::sync::LazyLock::new(|| regex::Regex::new($pattern).unwrap());
        &*REGEX
    }};
}
pub(crate) use regex;

/// An image of the page's, to be kept in `paper_assets/`.
pub(super) struct Asset {
    pub(super) name: String,
    pub(super) mime: &'static str,
    pub(super) bytes: Vec<u8>,
    /// The web address it came from; none for one written into the page.
    pub(super) source: Option<String>,
}

pub(super) struct WebPage {
    pub(super) title: Option<String>,
    pub(super) body: String,
    pub(super) assets: Vec<Asset>,
    /// One per link written in a script-drawn figure's place, in order.
    pub(super) figures: Vec<DrawnFigure>,
}

/// The words of that link, which `web_stills` finds in a stored page.
pub(super) const DRAWN_FIGURE: &str = "Interactive figure on the web page";

/// Where a figure the page's scripts draw is on the page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct DrawnFigure {
    /// The address the link names; its fragment is the element's id.
    pub(super) url: String,
    /// The element's place among the page's `figure` elements, and how many
    /// there are: all that names one without an id.
    pub(super) nth: Option<(usize, usize)>,
}

/// Fewer letters and digits than this is a shell page, a bot wall or a page
/// its scripts have yet to fill.
const LEAST_PROSE: usize = 500;

/// The walks below recurse and look up each element's ancestors, so a page
/// nested deeper than any article is refused rather than allowed to overflow
/// the stack.
const DEEPEST: usize = 400;

/// The walks run on their own thread: the app's background threads have only
/// the system's small default stack.
const WALKING_STACK: usize = 16 * 1024 * 1024;

impl WebPage {
    pub(super) fn has_enough_text(&self) -> bool {
        let prose = regex!(r"\]\([^)]*\)|<[^>]*>").replace_all(&self.body, "");
        prose.chars().filter(|c| c.is_alphanumeric()).take(LEAST_PROSE).count() == LEAST_PROSE
    }
}

fn element_text(element: ElementRef) -> String {
    element.text().collect()
}

fn has_class(element: &ElementRef, names: &[&str]) -> bool {
    element.value().classes().any(|class| names.contains(&class))
}

fn named(element: &ElementRef, names: &[&str]) -> bool {
    names.contains(&element.value().name())
}

fn is_heading(element: &ElementRef) -> bool {
    named(element, &["h1", "h2", "h3", "h4", "h5", "h6"])
}

fn ancestors<'a>(element: &ElementRef<'a>) -> impl Iterator<Item = ElementRef<'a>> {
    element.ancestors().filter_map(ElementRef::wrap)
}

/// Runs of white space as one space, invisible characters left out.
fn squash(text: &str) -> String {
    let mut out = String::new();
    let mut gap = false;
    for c in text.chars() {
        if c.is_whitespace() {
            gap = true;
        } else if !matches!(c, '\u{200b}' | '\u{ad}' | '\u{feff}') {
            if gap && !out.is_empty() {
                out.push(' ');
            }
            gap = false;
            out.push(c);
        }
    }
    out
}

fn base_url(document: &Html, url: &str) -> Option<Url> {
    let url = Url::parse(url).ok()?;
    let base = document
        .root_element()
        .descendent_elements()
        .find(|e| e.value().name() == "base")
        .and_then(|e| e.attr("href"))
        .and_then(|href| url.join(href).ok());
    Some(base.unwrap_or(url))
}

fn too_deep(document: &Html) -> bool {
    let mut pending = vec![(document.tree.root(), 0)];
    while let Some((node, depth)) = pending.pop() {
        if depth > DEEPEST {
            return true;
        }
        pending.extend(node.children().map(|child| (child, depth + 1)));
    }
    false
}

fn page_title(document: &Html) -> Option<String> {
    let elements = || document.root_element().descendent_elements();
    let meta = elements()
        .find(|e| e.value().name() == "meta" && e.attr("property") == Some("og:title"))
        .and_then(|e| e.attr("content"))
        .map(squash)
        .filter(|title| !title.is_empty());
    meta.or_else(|| {
        elements()
            .find(|e| e.value().name() == "title")
            .map(|e| squash(&element_text(e)))
            .filter(|title| !title.is_empty())
    })
}

/// The address of the one frame a page shows, for a page that is only the
/// window around another, as a hosted app's page is. Read it only when the
/// page itself holds no article.
pub(super) fn framed_url(html: &str, url: &str) -> Option<String> {
    let document = Html::parse_document(html);
    let base = base_url(&document, url)?;
    let hidden = |e: &ElementRef| {
        e.attr("hidden").is_some()
            || e.attr("style").is_some_and(|s| {
                let style = s.replace(' ', "");
                style.contains("display:none") || style.contains("visibility:hidden")
            })
            || ["width", "height"].iter().any(|side| matches!(e.attr(side), Some("0" | "1")))
    };
    let mut frames = document.root_element().descendent_elements().filter(|e| {
        e.value().name() == "iframe"
            && !hidden(e)
            && !e.attr("src").is_some_and(blocks::is_video_address)
    });
    let (Some(frame), None) = (frames.next(), frames.next()) else { return None };
    let joined = base.join(frame.attr("src")?).ok()?;
    matches!(joined.scheme(), "http" | "https").then(|| joined.to_string())
}

/// The bibliography file a page's own citation keys are looked up in.
pub(super) fn bibliography_url(html: &str, url: &str) -> Option<String> {
    let document = Html::parse_document(html);
    let base = base_url(&document, url)?;
    let source = document
        .root_element()
        .descendent_elements()
        .find(|e| e.value().name() == "d-bibliography")
        .and_then(|e| e.attr("src"))?;
    let joined = base.join(source).ok()?;
    matches!(joined.scheme(), "http" | "https").then(|| joined.to_string())
}

struct Converter {
    base: Url,
    /// Elements left out: navigation, share buttons, hidden copies.
    dropped: HashSet<NodeId>,
    /// Elements holding a block, which are walked as blocks themselves.
    blocky: HashSet<NodeId>,
    config: RefCell<config::Config>,
    notes: RefCell<Vec<String>>,
    note_targets: HashMap<String, NodeId>,
    note_numbers: RefCell<HashMap<String, usize>>,
    citations: RefCell<Vec<String>>,
    bibliography: refs::Bibliography,
    /// Anchors the article links to, which must survive in the Markdown.
    linked: HashSet<String>,
    /// Anchor ids of headings, to the slug the reader gives that heading.
    slugs: HashMap<String, String>,
    equation: Cell<usize>,
    /// Each equation label, to the number or tag a reference to it shows.
    labels: RefCell<HashMap<String, tex::Label>>,
    /// References waiting for those.
    held: RefCell<Vec<tex::Held>>,
    captioning: Cell<bool>,
    note_depth: Cell<usize>,
    assets: RefCell<Vec<Asset>>,
    /// The page's `figure` elements in document order.
    all_figures: Vec<NodeId>,
    drawn: RefCell<Vec<DrawnFigure>>,
}

/// `html`, as fetched from `url`, as Markdown; `bibliography` is the text of
/// the file `bibliography_url` named. `None` when no article could be read.
pub(super) fn convert(html: &str, url: &str, bibliography: Option<&str>) -> Option<WebPage> {
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .stack_size(WALKING_STACK)
            .spawn_scoped(scope, || walk(html, url, bibliography))
            .ok()?
            .join()
            .ok()?
    })
}

fn walk(html: &str, url: &str, bibliography: Option<&str>) -> Option<WebPage> {
    let mut document = Html::parse_document(html);
    stream::settle(&mut document);
    if too_deep(&document) {
        return None;
    }
    let base = base_url(&document, url)?;
    let article = article::choose(&document, &base);
    let mut blocky = HashSet::new();
    for element in document.root_element().descendent_elements() {
        if !named(&element, blocks::BLOCK) {
            continue;
        }
        for ancestor in element.ancestors() {
            if !blocky.insert(ancestor.id()) {
                break;
            }
        }
    }
    let mut converter = Converter {
        base,
        dropped: article.dropped,
        blocky,
        config: RefCell::new(config::Config::read(&document)),
        notes: RefCell::default(),
        note_targets: HashMap::new(),
        note_numbers: RefCell::default(),
        citations: RefCell::default(),
        bibliography: refs::Bibliography::read(&document, bibliography),
        linked: HashSet::new(),
        slugs: HashMap::new(),
        equation: Cell::new(0),
        labels: RefCell::default(),
        held: RefCell::default(),
        captioning: Cell::new(false),
        note_depth: Cell::new(0),
        assets: RefCell::default(),
        all_figures: document
            .root_element()
            .descendent_elements()
            .filter(|e| e.value().name() == "figure")
            .map(|e| e.id())
            .collect(),
        drawn: RefCell::default(),
    };
    converter.prepare(&document, &article.roots);
    converter.drop_note_lists(&document);
    let mut out = Vec::new();
    for root in &article.roots {
        out.extend(converter.blocks(*root));
    }
    // A heading whose section was all left out heads nothing.
    while out.last().is_some_and(|block| regex!(r"^#{1,6} [^\n]*$").is_match(block)) {
        out.pop();
    }
    let notes = converter.notes.borrow().clone();
    out.extend(
        notes
            .iter()
            .enumerate()
            .filter(|(_, note)| !note.is_empty())
            .map(|(index, note)| format!("[^{}]: {note}", index + 1)),
    );
    out.extend(converter.references());
    if out.is_empty() {
        return None;
    }
    let mut body = regex!(r"[ \t]+\n").replace_all(&out.join("\n\n"), "\n").into_owned();
    body.push('\n');
    let body = converter.fill_references(&body);
    Some(WebPage {
        title: page_title(&document),
        body,
        assets: converter.assets.into_inner(),
        figures: converter.drawn.into_inner(),
    })
}
