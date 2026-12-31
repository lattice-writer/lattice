//! The part of a citation's card that says which paper it cites, one face
//! for the source editor's card ([`super::cards`]) and the PDF's: the key,
//! the title, the authors, the venue and year, what is known about the entry
//! (Crossref's word, its arXiv id or DOI) and whether the library has its
//! full text. The web editors' cards draw the same face from
//! `src/editor/citation-card.ts`; a change to what a card says goes to both.

use gpui::{
    AnyElement, App, ClickEvent, Div, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, Pixels, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
    div, prelude::FluentBuilder as _, px,
};
use lattice_i18n::t;
use lattice_ui::{
    ActiveLattice as _, Icon, TextRole, TextRoleStyle as _,
    components::{Badge, BadgeTone},
};

use super::{
    card_uses,
    cards::{byline_authors, reading_font},
    citation_library::Health,
};

/// What a card says of the cited paper, however it was found.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CitationFace {
    /// The project's citation key, shown above a title of its own.
    pub key: Option<String>,
    pub title: String,
    /// The author list as BibTeX writes it.
    pub authors: String,
    pub venue: String,
    pub year: String,
    /// "arXiv 1706.03762", else the DOI, else the site
    /// ([`super::cards::source_label`]).
    pub source: Option<String>,
    /// Crossref's word on the paper, and its full explanation.
    pub health: Option<(Health, Option<String>)>,
    /// Whether the library has its full text; `None` when the library does
    /// not list it.
    pub full_text: Option<bool>,
}

/// What a click on the title does.
pub type OpenTitle = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

impl CitationFace {
    /// Draw the face into `card`, a card `width` wide. `row_end` are the
    /// buttons at the end of the library's line (the PDF card's), which
    /// shows even with nothing to say of the library when there are any.
    pub fn draw(
        &self,
        card: Div,
        width: Pixels,
        open: Option<OpenTitle>,
        row_end: Vec<AnyElement>,
        cx: &App,
    ) -> Div {
        let palette = cx.palette().clone();
        let (reading, fallbacks) = reading_font(cx);
        let heading = if self.title.is_empty() {
            self.key.clone().unwrap_or_default()
        } else {
            self.title.clone()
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
            .id("citation-card-title")
            .self_start()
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
        let publication = [self.venue.as_str(), self.year.as_str()]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(",\u{a0}");
        let health = self.health.clone().map(|(health, tip)| {
            let badge = match health {
                Health::Verified => Badge::new(t!("Verified by Crossref"))
                    .tone(BadgeTone::Success)
                    .icon(Icon::CHECK),
                Health::Warning(kind) => Badge::new(kind)
                    .tone(BadgeTone::Warning)
                    .icon(Icon::TRIANGLE_ALERT),
            };
            let tip = tip.unwrap_or_default();
            div()
                .id("citation-card-health")
                .min_w_0()
                .max_w_full()
                .when(!tip.is_empty(), |fact| fact.tooltip(card_uses::tip(tip)))
                .child(badge.shrinks())
        });
        let source = self.source.clone().map(|source| {
            div()
                .id("citation-card-source")
                .min_w_0()
                .max_w_full()
                .tooltip(card_uses::tip(source.clone()))
                .child(Badge::new(SharedString::from(source)).shrinks())
        });
        let status = self.full_text.map(|full_text| {
            if full_text {
                t!("Full text in Papers")
            } else {
                t!("No full text")
            }
        });
        card.when_some(
            self.key.clone().filter(|_| !self.title.is_empty()),
            |card, key| {
                card.child(
                    div()
                        .self_start()
                        .max_w_full()
                        .mb(px(4.))
                        .px(px(6.))
                        .py(px(1.))
                        .rounded(px(4.))
                        .bg(palette.hover)
                        .text_color(palette.text)
                        .font_family(cx.lattice().fonts.editor.clone())
                        .text_size(
                            lattice_ui::TextRole::Micro.size(lattice_ui::TypeScale::Interface),
                        )
                        .line_height(lattice_ui::tokens::LEADING_MICRO)
                        .truncate()
                        .child(key),
                )
            },
        )
        .child(title)
        .when_some(byline_authors(&self.authors), |card, byline| {
            card.child(
                div()
                    .mt(px(2.))
                    .text_role(TextRole::Caption, cx)
                    .text_color(palette.text_secondary)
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
                .text_color(palette.text_secondary)
                .line_clamp(2)
                .child(publication);
            venue.text_style().font_fallbacks = Some(fallbacks);
            card.child(venue)
        })
        .when(source.is_some() || health.is_some(), |card| {
            card.child(
                div()
                    .max_w_full()
                    .mt(px(8.))
                    .flex()
                    .flex_wrap()
                    .gap(px(4.))
                    .children(health)
                    .children(source),
            )
        })
        .when(status.is_some() || !row_end.is_empty(), |card| {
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
                            .text_color(palette.text_secondary)
                            .children(status),
                    )
                    .child(div().flex().items_center().gap(px(4.)).children(row_end)),
            )
        })
    }
}
