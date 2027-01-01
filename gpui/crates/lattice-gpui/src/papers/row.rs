//! One paper in the list, as the Tauri app draws it (`paper-row.tsx`,
//! `.paper-row` in `app-shell.css`): its glyph on the Project tree's icon
//! gutter, the title (two lines before the ellipsis in a narrow panel), and
//! the times the manuscript cites it at the end; under them the byline of
//! who, when and where, then a search's matching lines and any
//! citation-health notice.
//!
//! - The row stands 8px in on a 6px corner with 10px over and under; rows
//!   are 2px apart with a hairline between them at rest, which a lit or
//!   open row hides on both sides.
//! - The fill under the pointer is the list's fluid hover; the open (or, in
//!   a wide panel, selected) row keeps the tree's selected fill instead.
//! - Hovered or open, the row's actions join the byline's line at its end,
//!   fading in on the fast tier; the line stays one line tall, so the rows
//!   below never move. They keep their own width and the byline gives way to
//!   them; a narrow row puts some or all behind ⋯ (`row/fit.rs`).
//! - A wide panel lays the rows out as a table (Title, Authors, Year,
//!   Venue, Cited), one line each, the actions at the end of the title's
//!   column.

use lattice_i18n::t;
use std::{ops::Range, sync::Arc};

use gpui::AnimationExt as _;
use gpui::{
    AnyElement, AnyView, App, Context, Div, ElementId, HighlightStyle, InteractiveElement as _,
    IntoElement, MouseButton, ParentElement as _, SharedString, StatefulInteractiveElement as _,
    Styled as _, StyledText, Window, div, prelude::FluentBuilder as _, px,
};
use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenuItem};
use lattice_core::papers::PaperSummary;
use lattice_ui::{
    ActiveLattice as _, Icon, Palette, TextRole, TextRoleStyle as _,
    components::LatticeTooltip,
    icons::{ICON, ICON_SMALL},
    interaction::{fade, mix, track_pointer, track_pointer_and_hover, use_interaction},
    motion::Motion,
    tokens::FONT_WEIGHT_REGULAR,
};

use super::{FetchState, PapersEvent, PapersPanel, add_sheet::facts_view::missing_line, model};

mod actions;
mod byline;
pub(super) mod fit;
mod hits;
mod marks;
use marks::open_tip;

#[cfg(target_os = "macos")]
const REVEAL_LABEL: &str = lattice_i18n::n!("Show in Finder");
#[cfg(target_os = "windows")]
const REVEAL_LABEL: &str = lattice_i18n::n!("Show in Explorer");
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
const REVEAL_LABEL: &str = lattice_i18n::n!("Show in file manager");

/// The table's columns after the glyph and title: Authors, Year, Venue,
/// Cited (`--paper-table-columns`).
pub const TABLE_AUTHORS: f32 = 200.;
pub const TABLE_YEAR: f32 = 52.;
pub const TABLE_VENUE: f32 = 170.;
pub const TABLE_CITED: f32 = 52.;
/// The table's gap between columns, and its rows' inset.
pub const TABLE_GAP: f32 = 12.;
/// The narrowest list the table's columns still leave the title room in.
pub const TABLE_FROM: f32 = 840.;
/// Between the byline and the actions.
const META_GAP: f32 = 6.;

/// What one row draws, gathered by the list.
pub struct RowFacts {
    /// The venue as the list names it, and as the entry writes it.
    pub venue: Option<(String, String)>,
    pub uses: Option<usize>,
    pub fetch: Option<FetchState>,
    /// The open paper's row.
    pub current: bool,
    /// The selected row of a wide panel.
    pub selected: bool,
    /// Added from this window: the row keeps its key out to copy.
    pub recent: bool,
    /// The fluid hover lights this row, or the one before it: either hides
    /// the hairline above it.
    pub lit: bool,
    pub lit_before: bool,
    /// The row before it is lit as current or selected.
    pub held_before: bool,
    /// A row above it in the same list: it draws the hairline over itself.
    pub after_row: bool,
    /// The row's own width.
    pub width: f32,
    pub table: bool,
    pub hits: Option<(Vec<model::LineHit>, bool)>,
}

pub(super) fn glyph(
    paper: &PaperSummary,
    fetch: Option<FetchState>,
    palette: &Palette,
    cx: &gpui::App,
) -> AnyElement {
    let icon = match fetch {
        Some(FetchState::Loading) => Icon::LOADER,
        _ if model::is_web_page(paper) => Icon::GLOBE,
        Some(FetchState::Fetched) => Icon::FILE_TEXT,
        None => match model::reading_state(paper) {
            model::ReadingState::FullText => Icon::FILE_TEXT,
            model::ReadingState::Downloadable => Icon::FILE_DOWN,
            model::ReadingState::Citation => Icon::FILE,
        },
    };
    let size = if fetch == Some(FetchState::Loading) {
        ICON_SMALL
    } else {
        ICON
    };
    div()
        .flex_none()
        .w(px(16.))
        .h(px(18.))
        .flex()
        .items_center()
        .justify_center()
        .child(lattice_ui::loading::mark(
            "paper-row-glyph",
            icon,
            size,
            palette.text_secondary,
            cx,
        ))
        .into_any_element()
}

/// `text` with its matched ranges marked, as the Find dialog marks them.
pub fn marked(text: &str, highlights: &[Range<usize>], palette: &Palette) -> StyledText {
    let mark = HighlightStyle {
        background_color: Some(palette.search_match),
        ..Default::default()
    };
    let mut at = 0;
    let mut ranges: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
    for range in highlights {
        if range.start >= at
            && range.start < range.end
            && range.end <= text.len()
            && text.is_char_boundary(range.start)
            && text.is_char_boundary(range.end)
        {
            ranges.push((range.clone(), mark));
            at = range.end;
        }
    }
    StyledText::new(SharedString::from(text.to_string())).with_highlights(ranges)
}

pub fn tooltip(
    text: impl Into<SharedString>,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text = text.into();
    move |_, cx| LatticeTooltip::view(text.clone(), None, cx)
}

/// A control inside a row: a press there is the control's, not the row's.
fn inside_row(element: gpui::Stateful<Div>) -> gpui::Stateful<Div> {
    element.on_mouse_down(MouseButton::Left, |_, window, cx| {
        window.prevent_default();
        cx.stop_propagation();
    })
}

fn child_id(id: &ElementId, name: &'static str) -> ElementId {
    ElementId::NamedChild(Arc::new(id.clone()), name.into())
}

/// Where a scenario reads what a row draws: a child recording its parent's
/// bounds, which must be `relative`.
fn probe(paper_key: &str, part: &'static str) -> Option<AnyElement> {
    lattice_ui::parity::enabled()
        .then(|| lattice_ui::parity::probe(format!("papers/row/{paper_key}/{part}")))
        .flatten()
}

impl PapersPanel {
    pub(super) fn render_row(
        &mut self,
        paper: &PaperSummary,
        facts: RowFacts,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = cx.palette().clone();
        let key = model::paper_key(paper);
        // What the row's probes are named by.
        let cited = paper.citation_key.clone().unwrap_or_else(|| key.clone());
        let row_id = ElementId::Name(SharedString::from(format!("paper-row:{key}")));
        let (interaction, pointer) = use_interaction(row_id.clone(), window, cx);
        // The key and actions show under the pointer, on the open row and on
        // a row just added; the selected row of a wide panel leaves them to
        // its inspector.
        // The row's content, less the glyph's gutter.
        let line = facts.width - 22.;
        let drawn = fit::actions(
            if facts.table { fit::ALL_FROM } else { line },
            paper.citation_key.is_some(),
            model::link_url(paper).is_some(),
        );
        if drawn.menu.is_empty() && self.row_menu.as_deref() == Some(key.as_str()) {
            self.row_menu = None;
        }
        // Copied from ⋯, the row stays lit while ⋯ shows the check.
        let flashing = drawn.menu.contains(&fit::Act::Copy)
            && paper
                .citation_key
                .as_deref()
                .is_some_and(|key| lattice_ui::copy_flash::active(key, cx));
        let reveal = interaction.pointer.hovered
            || self.row_menu.as_deref() == Some(key.as_str())
            || flashing
            || (!facts.selected && (facts.current || facts.recent));
        let shown = fade(
            child_id(&row_id, "actions"),
            reveal,
            Motion::Fast,
            window,
            cx,
        );
        let hairline = fade(
            child_id(&row_id, "hairline"),
            facts.after_row
                && !(facts.lit
                    || facts.lit_before
                    || facts.current
                    || facts.selected
                    || facts.held_before),
            Motion::Fast,
            window,
            cx,
        );
        let authors = model::short_authors(paper);
        let year = paper
            .year
            .as_deref()
            .map(str::trim)
            .filter(|year| !year.is_empty())
            .map(str::to_string);
        // A row names its paper by title, authors and year alone; where it
        // came from stands in only when the entry records neither.
        let source = if paper.local_only {
            // A PDF file no public record was found for, added to read.
            let incomplete = authors.is_none() || year.is_none();
            Some(model::byline_of([
                t!("Local only · no public record"),
                if incomplete {
                    t!("Incomplete details")
                } else {
                    ""
                },
            ]))
        } else if authors.is_none() && year.is_none() {
            model::source_label(paper)
        } else {
            None
        };
        let (pad_x, pad_y) = if facts.table { (12., 8.) } else { (8., 10.) };

        let title = div()
            .relative()
            .flex_1()
            .min_w_0()
            .text_role(TextRole::Body, cx)
            .line_height(px(18.))
            .font_weight(FONT_WEIGHT_REGULAR)
            .text_color(palette.text)
            .map(|title| {
                if facts.table {
                    title.truncate()
                } else {
                    title.line_clamp(2)
                }
            })
            .child(paper.title.clone())
            .children(probe(&cited, "title"));
        let uses = facts.uses.map(|uses| {
            div()
                .relative()
                .flex_none()
                .h(px(18.))
                .flex()
                .items_center()
                .children(probe(&cited, "uses"))
                .when(facts.table, |cell| cell.w(px(TABLE_CITED)).justify_end())
                .text_role(TextRole::Caption, cx)
                .text_color(palette.text_secondary)
                .child(if uses > 0 {
                    format!("{}×", lattice_i18n::format_count(uses as i64))
                } else {
                    "—".to_string()
                })
        });

        // The named key is Copy's own; a table's title column keeps icons.
        let drawn = if facts.table {
            fit::Actions {
                named: false,
                ..drawn
            }
        } else {
            drawn
        };
        let strong = facts.current || facts.selected;
        let actions =
            (shown > 0.).then(|| self.row_actions(paper, &row_id, drawn, strong, window, cx));
        let actions_width = actions.as_ref().map_or(0., |actions| actions.width);
        let actions = actions.map(|actions| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .opacity(shown)
                .children(actions.elements)
        });

        // The pointer coming to a readable paper says it is likely to be
        // opened (`reportIntent`).
        let likely = model::readable(paper).then(|| (cx.entity().downgrade(), paper.clone()));
        let mut row =
            track_pointer_and_hover(div().id(row_id.clone()), pointer, move |hovered, _, cx| {
                if let (true, Some((view, paper))) = (*hovered, &likely) {
                    view.update(cx, |_, cx| {
                        cx.emit(PapersEvent::Likely(Box::new(paper.clone())))
                    })
                    .ok();
                }
            })
            .relative()
            .flex()
            .flex_col()
            .min_w_0()
            .when(facts.after_row, |row| row.mt(px(2.)))
            .px(px(pad_x))
            .py(px(pad_y))
            .rounded(px(6.))
            .when(facts.current || facts.selected, |row| {
                row.bg(palette.row_selected)
            })
            .when(model::can_activate(paper) || self.wide(), |row| {
                row.cursor_pointer()
            })
            // Hairlines part the rows at rest, under the text.
            .child(
                div()
                    .absolute()
                    .top(px(-2.))
                    .left(px(pad_x))
                    .right(px(pad_x))
                    .h(px(1.))
                    .bg(palette.line)
                    .opacity(hairline),
            )
            // A paper just added holds the accent's soft wash for four slow
            // tiers, then lets it go over one (`paper-just-added`); the text
            // draws over it.
            .when(facts.recent && !cx.reduce_motion(), |row| {
                let token = lattice_ui::Motion::Slow.token();
                let hold = token.duration.as_secs_f32() * 4.;
                let total = hold + token.duration.as_secs_f32();
                row.child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(px(6.))
                        .bg(palette.accent_soft)
                        .with_animation(
                            ElementId::Name(format!("paper-just-added:{key}").into()),
                            gpui::Animation::new(std::time::Duration::from_secs_f32(total)),
                            move |wash, t| {
                                let fading = ((t * total - hold) / (total - hold)).clamp(0., 1.);
                                wash.opacity(1. - token.ease.sample(fading))
                            },
                        ),
                )
            })
            // What a click would do with it, named before it happens.
            .tooltip(tooltip(open_tip(paper)))
            // The keyboard's ring lies inside the row's corners
            // (`.paper-open:focus-visible`).
            .when(self.rings(&key, 0, window), |row| {
                row.child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(px(6.))
                        .border_2()
                        .border_color(palette.focus),
                )
            })
            .children(self.reveal_probe(&key, 0, cx));
        // Dragged, it cites the paper where it lands (`drag.rs`).
        row = self.paper_drag_source(row, paper, facts.width);
        {
            let view = cx.entity().downgrade();
            let opened = paper.clone();
            let wide = self.wide();
            let select_key = key.clone();
            row = row.on_click(move |event, window, cx| {
                view.update(cx, |this, cx| {
                    this.point_at(&select_key, 0);
                    // Wide, a click selects and a double click opens;
                    // narrower, a click opens.
                    if wide && event.click_count() == 1 {
                        this.select(Some(select_key.clone()), cx);
                    } else if model::can_activate(&opened) {
                        this.activate(&opened, None, window, cx);
                    }
                })
                .ok();
            });
        }

        let glyph = glyph(paper, facts.fetch, &palette, cx);
        if facts.table {
            let cell = |name: &'static str, text: Option<String>, width: f32| {
                div()
                    .relative()
                    .flex_none()
                    .w(px(width))
                    .min_w_0()
                    .text_role(TextRole::Caption, cx)
                    .line_height(px(18.))
                    .text_color(palette.text_secondary)
                    .child(div().truncate().children(text))
                    .children(probe(&cited, name))
            };
            let (venue, full) = facts.venue.unwrap_or_default();
            let venue = cell("venue", Some(venue), TABLE_VENUE)
                .id(child_id(&row_id, "venue"))
                .when(!full.is_empty(), |venue| venue.tooltip(tooltip(full)));
            // The actions end the title's column, which gives them its room.
            let title_cell = div()
                .flex()
                .flex_1()
                .min_w_0()
                .h(px(18.))
                .items_center()
                .gap(px(6.))
                .child(title)
                .children(actions)
                .relative()
                .children(probe(&cited, "table"));
            row = row.child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(TABLE_GAP))
                    .min_w_0()
                    .child(glyph)
                    .child(title_cell)
                    .child(cell(
                        "authors",
                        authors.clone().or(source.clone()),
                        TABLE_AUTHORS,
                    ))
                    .child(cell("year", year.clone(), TABLE_YEAR))
                    .child(venue)
                    .child(div().flex_none().w(px(TABLE_CITED)).children(uses)),
            );
        } else {
            row = row.child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(6.))
                    .min_w_0()
                    .child(glyph)
                    .child(title)
                    .children(uses),
            );
            let byline = byline::Byline {
                authors,
                year,
                venue: facts.venue,
                source,
            };
            // A lit line too narrow for both shows the actions alone.
            let byline = (!byline.is_empty() && !(actions.is_some() && line < fit::BYLINE_FROM))
                .then(|| {
                    let taken = if actions.is_some() {
                        actions_width + META_GAP
                    } else {
                        0.
                    };
                    byline.render(&cited, &row_id, line - taken, window, cx)
                });
            row = row.child(
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(META_GAP))
                    .h(px(16.))
                    .min_w_0()
                    .mt(px(4.))
                    .pl(px(22.))
                    .children(byline)
                    .children(actions),
            );
        }
        let lacking = self.just_lacking.as_ref().filter(|(key, missing)| {
            facts.recent && !missing.is_empty() && paper.citation_key.as_ref() == Some(key)
        });
        if let Some((_, missing)) = lacking {
            row = row.child(
                missing_line(missing, cx)
                    .relative()
                    .mt(px(4.))
                    .pl(px(22.))
                    .children(probe(&cited, "missing")),
            );
        }
        if let Some((hits, expanded)) = facts.hits.filter(|(hits, _)| !hits.is_empty()) {
            row = row.child(self.render_hits(&key, paper, hits, expanded, facts.table, window, cx));
        }
        if let Some((kind, detail)) = model::health_parts(paper.citation_health.as_ref()) {
            row = row.child(self.render_health(
                paper,
                &row_id,
                kind,
                detail,
                facts.table,
                window,
                cx,
            ));
        }

        // The right-click menu opens its web page, and a paper with a local
        // file reveals it as a tree file's menu does; a paper with neither
        // stays bare.
        let link = model::link_url(paper);
        let readable = model::readable(paper);
        if !readable && link.is_none() {
            return row.into_any_element();
        }
        let view = cx.entity().downgrade();
        let menu_paper = paper.clone();
        let root = self.root.clone();
        let fixable = self
            .fixable_formulas
            .get(&menu_paper.arxiv_id)
            .is_some_and(|seen| seen.1);
        row.context_menu(move |menu, _, _| {
            let mut menu = menu;
            if readable {
                let (view, paper) = (view.clone(), menu_paper.clone());
                menu = menu.item(
                    PopupMenuItem::new(t!("Open to the side"))
                        .icon(Icon::COLUMNS_2.kit())
                        .on_click(move |_, _, cx| {
                            view.update(cx, |_, cx| {
                                cx.emit(PapersEvent::ReadBeside(Box::new(paper.clone())))
                            })
                            .ok();
                        }),
                );
            }
            if let Some(link) = link.clone() {
                menu = menu.item(
                    PopupMenuItem::new(t!("Open link in browser"))
                        .icon(Icon::EXTERNAL_LINK.kit())
                        .on_click(move |_, _, cx| model::open_link(&link, cx)),
                );
            }
            if fixable {
                menu = menu.item(super::formulas::menu_item(view.clone(), menu_paper.clone()));
            }
            if super::web_refresh::refetchable(root.as_deref(), &menu_paper) {
                menu = menu.item(super::web_refresh::menu_item(
                    view.clone(),
                    menu_paper.clone(),
                ));
            }
            if readable {
                let (view, paper) = (view.clone(), menu_paper.clone());
                menu = menu.item(
                    PopupMenuItem::new(lattice_i18n::tr(REVEAL_LABEL))
                        .icon(Icon::FOLDER_OPEN.kit())
                        .on_click(move |_, _, cx| {
                            view.update(cx, |this, cx| this.reveal(&paper, cx)).ok();
                        }),
                );
            }
            menu
        })
        .into_any_element()
    }

    /// A citation-health notice: the chip, then who reported it and when.
    /// One that links out is a control of its own above the row.
    #[allow(clippy::too_many_arguments)]
    fn render_health(
        &self,
        paper: &PaperSummary,
        row_id: &ElementId,
        kind: String,
        detail: String,
        table: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = cx.palette().clone();
        let health = paper.citation_health.as_ref();
        let retracted = health.is_some_and(|health| health.kind == "retracted");
        let (wash, ink) = if retracted {
            (palette.danger_soft, mix(palette.danger, palette.text, 0.2))
        } else {
            (
                palette.warning_soft,
                mix(palette.warning, palette.text, 0.22),
            )
        };
        let link = health
            .and_then(|health| health.link.clone())
            .filter(|link| model::openable_link(link));
        let title = model::health_title(health).unwrap_or_default();
        let id = child_id(row_id, "health");
        let (interaction, pointer) = use_interaction(id.clone(), window, cx);
        let chip = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .h(px(16.))
            .px(px(6.))
            .rounded(px(4.))
            .bg(mix(
                wash,
                mix(wash, palette.text.opacity(0.4), 0.15),
                if link.is_some() {
                    interaction.hover
                } else {
                    0.
                },
            ))
            .text_role(TextRole::Micro, cx)
            .font_weight(lattice_ui::tokens::FONT_WEIGHT_MEDIUM)
            .text_color(ink)
            .child(kind)
            .when(link.is_some(), |chip| {
                chip.child(Icon::ARROW_UP_RIGHT.element(px(11.), ink))
            });
        let notice = track_pointer(div().id(id), pointer)
            .flex()
            .items_center()
            .gap(px(6.))
            .min_w_0()
            .max_w_full()
            .child(chip)
            .when(!detail.is_empty(), |notice| {
                notice.child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_role(TextRole::Micro, cx)
                        .text_color(palette.text_secondary)
                        .child(detail),
                )
            })
            .tooltip(move |_, cx| LatticeTooltip::view(title.clone(), None, cx));
        let notice = match link {
            Some(link) => inside_row(notice)
                .cursor_pointer()
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    model::open_notice_link(&link, cx);
                })
                .into_any_element(),
            None => notice.into_any_element(),
        };
        div()
            .flex()
            .min_w_0()
            .mt(px(6.))
            .pl(px(22.))
            .when(table, |tags| tags.pl(px(22.)))
            .child(notice)
            .into_any_element()
    }
}
