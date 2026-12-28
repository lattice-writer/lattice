//! A citation's card over its link in the PDF. The pointer resting on a
//! link whose destination is `cite.KEY` (biblatex's `cite.N@KEY`) opens it
//! above the link (below when there is no room), kept in the window 8px from
//! its edges; it stays while the pointer is on the link or on it, and closes
//! 180 ms after it leaves both, or at once on a click, a scroll or zoom, or
//! Escape.
//!
//! An entry for a paper the library lacks offers Add to Papers, which asks
//! the host to open Add papers filled in from it.
//!
//! What it shows: the paper, when the project's bibliography has the key or
//! the library has what the reference list's entry names; else that entry's
//! own words, cut from the page the link lands on
//! (`lattice_core::pdf_citation`); and nothing when neither can be told. A
//! key is read from the link's destination name, never from the visible
//! number, and only the host knows whether a PDF's keys are its project's.
//! Hovering reads pages of the PDF and nothing else.

use std::{collections::HashMap, rc::Rc};

use futures::channel::oneshot;

use gpui::{
    AnyElement, App, FontWeight, Hsla, InteractiveElement as _, IntoElement, ParentElement as _,
    Pixels, SharedString, StatefulInteractiveElement as _, Styled as _, Task, Window, div, point,
    prelude::FluentBuilder as _, px,
};
use lattice_core::pdf_citation::{Glyph, Landing, PageGlyphs, Stop, add_seed, cited_entry};
use lattice_editor::latex::cards::{byline_authors, card_surface, reading_font};
use lattice_i18n::t;
use lattice_ui::{ActiveLattice as _, TextRole, TextRoleStyle as _, components::Button};

use super::*;
use crate::pdf::{citation_keys, text::Link, text::PageText};

/// How long the pointer rests on a citation before its card opens.
const OPEN_AFTER: Duration = Duration::from_millis(150);
/// How long the pointer may be off the link and the card before it closes.
const CLOSE_AFTER: Duration = Duration::from_millis(180);
const CARD_WIDTH: Pixels = px(360.);

/// A cited paper, as a card shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct CitedWork {
    /// The project's citation key; `None` for a paper found by its entry's
    /// words, whose PDF's keys are its own authors'.
    pub key: Option<String>,
    pub title: String,
    /// The author list as BibTeX writes it.
    pub authors: String,
    pub venue: String,
    pub year: String,
    /// Whether the library has its full text; `None` when the library does
    /// not list it.
    pub full_text: Option<bool>,
    /// What the title opens; `None` leaves it plain.
    pub opens: Option<OpensWork>,
}

/// What a card's title asks the host to open.
#[derive(Clone, Debug, PartialEq)]
pub enum OpensWork {
    /// The entry under this key of the project's bibliography.
    Citation(String),
    /// The library's paper with this `paper_key`.
    Paper(String),
}

/// What a citation's card shows.
#[derive(Clone, Debug, PartialEq)]
pub enum CitationContent {
    Work(CitedWork),
    /// The reference list's entry, for a paper the library does not have.
    Entry(String),
}

/// Looks a citation up: by its key, or by its entry's words.
pub type FindCitation = Rc<dyn Fn(&str, &App) -> Option<CitedWork>>;

/// What the host tells the PDF of the citations it can name.
#[derive(Clone)]
pub struct CitationLookup {
    /// By key, in the project's bibliography; only for the PDF the project
    /// itself compiles.
    pub by_key: FindCitation,
    /// By an entry of the PDF's reference list, in the library.
    pub by_entry: FindCitation,
}

/// The citation link the pointer is on, by its page and its index there.
#[derive(Clone, Copy, PartialEq)]
struct Target {
    page: usize,
    link: usize,
}

#[derive(Default)]
pub(in crate::pdf) struct CitationHover {
    /// The link the pointer is on, waiting out [`OPEN_AFTER`].
    pending: Option<(Target, Task<()>)>,
    /// The card shown: its link, what it says, and the scroll it was opened
    /// at (a scroll or zoom takes it away).
    shown: Option<Shown>,
    /// The pointer left the link and the card; it closes when this ends.
    closing: Option<Task<()>>,
    /// The card's bounds last frame, for placing it above or below.
    card: super::hover_card::CardBounds,
    /// The entry cut for a link, by page and index, until the document
    /// changes.
    entries: HashMap<(usize, usize), Option<String>>,
}

impl CitationHover {
    /// The document changed: what was read from it is stale.
    pub(super) fn forget_entries(&mut self) {
        self.entries.clear();
    }
}

struct Shown {
    target: Target,
    content: CitationContent,
    scroll: (f32, f32),
    scale: f32,
}

impl PdfView {
    /// Tell the viewer how to read the project's citations; `None` shows
    /// no cards.
    pub fn set_citations(&mut self, lookup: Option<CitationLookup>, cx: &mut Context<Self>) {
        self.citations = lookup;
        if self.citations.is_none() {
            self.dismiss_citation(cx);
        }
    }

    /// The citation link at (`x`, `y`) of `page`.
    fn citation_at(&self, page: usize, x: f32, y: f32) -> Option<Target> {
        self.citations.as_ref()?;
        let text = self.pages.get(page)?.text.as_ref()?;
        let (link, found) = text
            .links
            .iter()
            .enumerate()
            .find(|(_, link)| link.contains(x, y))?;
        citation_keys(found.name.as_deref()?)?;
        Some(Target { page, link })
    }

    fn citation_link(&self, target: Target) -> Option<&Link> {
        self.pages
            .get(target.page)?
            .text
            .as_ref()?
            .links
            .get(target.link)
    }

    /// The project's paper under the link's key, when it has one.
    fn keyed_work(&self, target: Target, cx: &App) -> Option<CitedWork> {
        let lookup = self.citations.as_ref()?;
        let (key, bare) = citation_keys(self.citation_link(target)?.name.as_deref()?)?;
        (lookup.by_key)(key, cx).or_else(|| (lookup.by_key)(bare?, cx))
    }

    /// The entry of the reference list the link lands on, cut from that page
    /// and the next, which are read if they are not yet.
    fn read_entry(&self, target: Target, cx: &mut Context<Self>) -> Option<Task<Option<String>>> {
        if let Some(cut) = self.citation.entries.get(&(target.page, target.link)) {
            return Some(Task::ready(cut.clone()));
        }
        let link = self.citation_link(target)?.clone();
        let LinkTarget::Page { page, x, y } = link.target else {
            return None;
        };
        let engine = self.engine.clone().ok()?;
        let doc = self.doc?;
        let info = &self.document.as_ref()?.info;
        let generation = info.generation;
        let held = |ix: usize| {
            let slot = self.pages.get(ix)?;
            (slot.text_generation == generation)
                .then(|| slot.text.clone())
                .flatten()
        };
        let source = self.pages.get(target.page)?.text.clone()?;
        let reads: Vec<_> = (page..(page + 2).min(info.page_sizes.len()))
            .map(|ix| {
                let text = held(ix).ok_or_else(|| engine.text(doc, generation, ix));
                (info.page_sizes[ix], text)
            })
            .collect();
        // Where other citations land ends the entry before them: those of
        // every page read so far.
        let stops: Vec<Stop> = self
            .pages
            .iter()
            .filter_map(|slot| slot.text.as_ref())
            .flat_map(|text| &text.links)
            .filter_map(|other| match (&other.name, &other.target) {
                (
                    Some(name),
                    &LinkTarget::Page {
                        page: at,
                        x: Some(x),
                        y: Some(y),
                    },
                ) if citation_keys(name).is_some() && (page..page + 2).contains(&at) => {
                    Some(Stop {
                        page: at - page,
                        x,
                        y,
                    })
                }
                _ => None,
            })
            .collect();
        Some(cx.background_spawn(cut_entry(reads, source, link, Landing { x, y }, stops)))
    }

    /// The pointer moved over the pages at a window `position`, no button
    /// held: a citation's card opens, waits, or starts closing.
    pub(in crate::pdf) fn hover_citation(
        &mut self,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let (x, y) = self.sheet_point(position);
        let over = self
            .layout
            .to_page(x, y)
            .and_then(|(page, x, y)| self.citation_at(page, x, y));
        let Some(target) = over else {
            self.leave_citation(cx);
            return;
        };
        let hover = &mut self.citation;
        if hover
            .shown
            .as_ref()
            .is_some_and(|shown| shown.target == target)
        {
            hover.closing = None;
            return;
        }
        if hover.pending.as_ref().is_some_and(|(at, _)| *at == target) {
            return;
        }
        hover.closing = None;
        let known = self.keyed_work(target, cx);
        let reading = match known {
            Some(_) => None,
            None => self.read_entry(target, cx),
        };
        // The pages are read while the pointer rests, not after.
        let rest = cx.background_executor().timer(OPEN_AFTER);
        let task = cx.spawn(async move |this, cx| {
            let entry = match reading {
                Some(reading) => reading.await,
                None => None,
            };
            rest.await;
            this.update(cx, |this, cx| {
                this.citation.pending = None;
                if known.is_none() {
                    this.citation
                        .entries
                        .insert((target.page, target.link), entry.clone());
                }
                let content = known.map(CitationContent::Work).or_else(|| {
                    let entry = entry?;
                    let lookup = this.citations.as_ref()?;
                    Some(match (lookup.by_entry)(&entry, cx) {
                        Some(work) => CitationContent::Work(work),
                        None => CitationContent::Entry(entry),
                    })
                });
                let Some(content) = content else {
                    return;
                };
                this.citation.shown = Some(Shown {
                    target,
                    content,
                    scroll: this.scroll_offset(),
                    scale: this.layout.scale,
                });
                cx.notify();
            })
            .ok();
        });
        self.citation.pending = Some((target, task));
        cx.notify();
    }

    /// The pointer is off every citation link and off the card: a card about
    /// to open does not, and one shown starts closing.
    pub(in crate::pdf) fn leave_citation(&mut self, cx: &mut Context<Self>) {
        self.citation.pending = None;
        self.close_citation_soon(cx);
    }

    /// A card shows or waits to open.
    pub(in crate::pdf) fn citation_active(&self) -> bool {
        self.citation.shown.is_some() || self.citation.pending.is_some()
    }

    /// Whether a window position is on the card shown.
    pub(in crate::pdf) fn on_citation_card(&self, position: Point<Pixels>) -> bool {
        self.citation.shown.is_some()
            && self
                .citation
                .card
                .get()
                .is_some_and(|card| card.contains(&position))
    }

    /// Close the card after [`CLOSE_AFTER`], unless the pointer comes back.
    fn close_citation_soon(&mut self, cx: &mut Context<Self>) {
        if self.citation.shown.is_none() || self.citation.closing.is_some() {
            return;
        }
        self.citation.closing = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(CLOSE_AFTER).await;
            this.update(cx, |this, cx| this.dismiss_citation(cx)).ok();
        }));
    }

    /// Close the card at once, and forget a card about to open.
    pub(in crate::pdf) fn dismiss_citation(&mut self, cx: &mut Context<Self>) {
        let had = self.citation.shown.take().is_some();
        self.citation.pending = None;
        self.citation.closing = None;
        if had {
            cx.notify();
        }
    }

    /// The card's Add to Papers: the host opens Add papers filled in from
    /// the entry shown. Nothing is written until the writer adds there.
    pub fn add_cited_entry(&mut self, cx: &mut Context<Self>) {
        let Some(CitationContent::Entry(entry)) = self.citation_card() else {
            return;
        };
        let seed = add_seed(entry);
        self.dismiss_citation(cx);
        cx.emit(PdfViewEvent::AddCitation(seed));
    }

    /// What the card shown says, for a scenario.
    pub fn citation_card(&self) -> Option<&CitationContent> {
        self.citation.shown.as_ref().map(|shown| &shown.content)
    }

    /// Where the card shown last drew, for a scenario to press its button.
    pub fn citation_card_bounds(&self) -> Option<Bounds<Pixels>> {
        self.citation
            .shown
            .as_ref()
            .and_then(|_| self.citation.card.get())
    }

    /// Where on the window the first link to `name` that is on screen
    /// centres, for a scenario to rest the pointer on.
    pub fn named_link_center(&self, name: &str) -> Option<Point<Pixels>> {
        let scale = self.layout.scale;
        let (scroll_x, scroll_y) = self.scroll_offset();
        let origin = self.viewport.origin;
        self.pages.iter().enumerate().find_map(|(ix, slot)| {
            let link = slot
                .text
                .as_ref()?
                .links
                .iter()
                .find(|link| link.name.as_deref() == Some(name))?;
            let page = self.layout.page(ix)?;
            Some(point(
                origin.x + px(page.x + (link.x0 + link.x1) / 2. * scale - scroll_x),
                origin.y + px(page.y + (link.y0 + link.y1) / 2. * scale - scroll_y),
            ))
        })
    }

    /// The card, drawn over everything at its link; `None` when none shows
    /// or its link has scrolled or zoomed away.
    pub(in crate::pdf) fn citation_card_element(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let shown = self.citation.shown.as_ref()?;
        if shown.scroll != self.scroll_offset() || shown.scale != self.layout.scale {
            // A scroll or zoom invalidates the hover (`scroll`/`wheel`
            // dismiss), after this frame.
            cx.defer_in(window, |this, _, cx| this.dismiss_citation(cx));
            return None;
        }
        let link = self.citation_link(shown.target)?.clone();
        let rect =
            self.page_box_on_window(shown.target.page, (link.x0, link.y0, link.x1, link.y1))?;
        let content = shown.content.clone();
        let view = cx.entity().downgrade();
        let opened = match &content {
            CitationContent::Work(CitedWork {
                opens: Some(opens), ..
            }) => {
                let (view, opens) = (view.clone(), opens.clone());
                Some(move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
                    view.update(cx, |this, cx| {
                        this.dismiss_citation(cx);
                        cx.emit(match &opens {
                            OpensWork::Citation(key) => PdfViewEvent::OpenCitation(key.clone()),
                            OpensWork::Paper(key) => PdfViewEvent::OpenPaper(key.clone()),
                        });
                    })
                    .ok();
                })
            }
            _ => None,
        };
        let add = matches!(content, CitationContent::Entry(_)).then(|| {
            let view = view.clone();
            Button::new("pdf-citation-add", t!("Add to Papers"))
                .ghost()
                .compact()
                .on_click(move |_, _, cx| {
                    view.update(cx, |this, cx| this.add_cited_entry(cx)).ok();
                })
        });
        let target = link.target.clone();
        let references = Button::new("pdf-citation-references", t!("View in references"))
            .ghost()
            .compact()
            .on_click(move |_, _, cx| {
                view.update(cx, |this, cx| {
                    this.dismiss_citation(cx);
                    this.follow(&target, cx);
                })
                .ok();
            });
        let hovered = cx.listener(|this, hovered: &bool, _, cx| {
            if *hovered {
                this.citation.closing = None;
            } else {
                this.close_citation_soon(cx);
            }
        });
        let card = citation_card(
            &content,
            opened,
            add,
            references,
            window.viewport_size().width,
            cx,
        );
        let content = div()
            .id("pdf-citation-card")
            .occlude()
            .on_hover(hovered)
            .child(card);
        let id = SharedString::from(format!(
            "pdf-citation-{}-{}",
            shown.target.page, shown.target.link
        ));
        let painted = self.citation.card.clone();
        let width = card_width(window.viewport_size().width);
        Some(self.hover_card(id, rect, width, painted, content, window, cx))
    }
}

/// A page's size, and its text or the read of it still under way.
type PageRead = (
    (f32, f32),
    Result<Arc<PageText>, oneshot::Receiver<anyhow::Result<Arc<PageText>>>>,
);

/// The entry `link` of `source` lands on, `pages` being the landing page and
/// the next.
async fn cut_entry(
    reads: Vec<PageRead>,
    source: Arc<PageText>,
    link: Link,
    to: Landing,
    stops: Vec<Stop>,
) -> Option<String> {
    let mut pages = Vec::new();
    for ((width, height), text) in reads {
        let text = match text {
            Ok(text) => text,
            Err(reading) => reading.await.ok()?.ok()?,
        };
        pages.push((glyphs(&text), width, height));
    }
    let pages: Vec<PageGlyphs> = pages
        .iter()
        .map(|(glyphs, width, height)| PageGlyphs {
            glyphs,
            width: *width,
            height: *height,
        })
        .collect();
    cited_entry(
        &glyphs(&source),
        (link.x0, link.y0, link.x1, link.y1),
        &pages,
        to,
        &stops,
    )
}

fn glyphs(text: &PageText) -> Vec<Glyph> {
    text.chars
        .iter()
        .map(|c| Glyph {
            ch: c.ch,
            x0: c.x0,
            y0: c.y0,
            x1: c.x1,
            y1: c.y1,
        })
        .collect()
}

/// The card's face: a paper's key, title (opening it through `open` when
/// given), authors, venue and year and whether its full text is here; or the
/// reference list's entry, with `add`; and the way to the list.
fn citation_card(
    content: &CitationContent,
    open: Option<impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static>,
    add: Option<Button>,
    references: Button,
    window_width: Pixels,
    cx: &App,
) -> AnyElement {
    let palette = cx.palette().clone();
    let secondary: Hsla = palette.text_secondary;
    let width = card_width(window_width);
    let (reading, fallbacks) = reading_font(cx);
    let card = card_surface(cx)
        .w(width)
        .items_start()
        .pt(px(12.))
        .px(px(16.))
        .pb(px(8.))
        .text_role(TextRole::Body, cx);
    let (card, full_text) = match content {
        CitationContent::Entry(entry) => {
            let mut words = div()
                .max_w_full()
                .font_family(reading)
                .text_size(lattice_ui::tokens::TEXT_BODY)
                .line_height(lattice_ui::tokens::LEADING_SUBTITLE)
                .text_color(palette.text)
                .line_clamp(8)
                .child(entry.clone());
            words.text_style().font_fallbacks = Some(fallbacks);
            (card.child(words), None)
        }
        CitationContent::Work(work) => {
            let heading = if work.title.is_empty() {
                work.key.clone().unwrap_or_default()
            } else {
                work.title.clone()
            };
            // A card this narrow steps its title down to the reading size.
            let (size, leading) = if width - px(32.) <= px(260.) {
                (
                    lattice_ui::tokens::TEXT_TYPESET,
                    lattice_ui::tokens::LEADING_BODY,
                )
            } else {
                (
                    lattice_ui::tokens::TEXT_TITLE,
                    lattice_ui::tokens::LEADING_TITLE,
                )
            };
            let mut title = div()
                .id("pdf-citation-card-title")
                .max_w_full()
                .font_family(reading.clone())
                .text_size(size)
                .line_height(leading)
                .font_weight(FontWeight::NORMAL)
                .text_color(palette.text)
                .line_clamp(4)
                .child(heading);
            title.text_style().font_fallbacks = Some(fallbacks.clone());
            let title = match open {
                Some(open) => title
                    .cursor_pointer()
                    .hover(|style| style.underline())
                    .on_click(open)
                    .into_any_element(),
                None => title.into_any_element(),
            };
            // No-break spaces keep the year with the venue's last word.
            let publication = [work.venue.as_str(), work.year.as_str()]
                .into_iter()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(",\u{a0}");
            let card = card
                .when_some(work.key.clone(), |card, key| {
                    card.child(
                        div()
                            .max_w_full()
                            .mb(px(4.))
                            .px(px(6.))
                            .py(px(1.))
                            .rounded(px(4.))
                            .bg(palette.hover)
                            .text_color(palette.text)
                            .font_family(cx.lattice().fonts.editor.clone())
                            .text_size(lattice_ui::tokens::TEXT_MICRO)
                            .line_height(lattice_ui::tokens::LEADING_MICRO)
                            .truncate()
                            .child(key),
                    )
                })
                .child(title)
                .when_some(byline_authors(&work.authors), |card, byline| {
                    card.child(
                        div()
                            .mt(px(2.))
                            .text_role(TextRole::Caption, cx)
                            .text_color(secondary)
                            .line_clamp(2)
                            .child(byline),
                    )
                })
                .when(!publication.is_empty(), |card| {
                    let mut venue = div()
                        .font_family(reading)
                        .text_size(lattice_ui::tokens::TEXT_BODY)
                        .line_height(lattice_ui::tokens::LEADING_SUBTITLE)
                        .italic()
                        .text_color(secondary)
                        .line_clamp(2)
                        .child(publication);
                    venue.text_style().font_fallbacks = Some(fallbacks);
                    card.child(venue)
                });
            (card, work.full_text)
        }
    };
    let status = full_text.map(|full_text| {
        if full_text {
            t!("Full text in Papers")
        } else {
            t!("No full text")
        }
    });
    card.child(
        div()
            .w_full()
            .mt(px(6.))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .child(
                div()
                    .text_role(TextRole::Caption, cx)
                    .text_color(secondary)
                    .children(status),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .children(add)
                    .child(references),
            ),
    )
    .into_any_element()
}

/// `width: min(360px, 100vw - 32px)`.
fn card_width(window_width: Pixels) -> Pixels {
    CARD_WIDTH.min(window_width - px(32.)).max(px(160.))
}
