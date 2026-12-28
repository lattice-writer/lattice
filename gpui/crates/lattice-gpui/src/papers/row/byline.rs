//! A row's byline: who, when and where, fitted to the width its actions
//! leave it. The year never gives way; the venue does first (`fit.rs`), then
//! the authors.

use gpui::{
    App, Div, ElementId, InteractiveElement as _, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div, prelude::FluentBuilder as _, px,
};
use lattice_ui::{ActiveLattice as _, TextRole, TextRoleStyle as _, typography::shaped_width};

use super::{
    child_id,
    fit::{self, Venue},
    probe, tooltip,
};

const PART_GAP: f32 = 12.;

pub(super) struct Byline {
    pub authors: Option<String>,
    pub year: Option<String>,
    /// The venue as the list names it, and as the entry writes it.
    pub venue: Option<(String, String)>,
    /// Where the paper came from, when it has no better name.
    pub source: Option<String>,
}

impl Byline {
    pub fn is_empty(&self) -> bool {
        self.authors.is_none()
            && self.year.is_none()
            && self.venue.is_none()
            && self.source.is_none()
    }

    /// Draw it into `room` px.
    pub fn render(
        self,
        paper_key: &str,
        row_id: &ElementId,
        room: f32,
        window: &Window,
        cx: &App,
    ) -> Div {
        let measure =
            |text: &str| f32::from(shaped_width(text, TextRole::Caption, None, window, cx)).ceil();
        let venue = self.venue.and_then(|(name, full)| {
            let lead: Vec<f32> = [&self.authors, &self.year]
                .into_iter()
                .flatten()
                .map(|text| measure(text) + PART_GAP)
                .collect();
            let left = room - lead.iter().sum::<f32>();
            let drawn = fit::venue(left, measure(&name), name.chars().count());
            (drawn != Venue::Hidden).then_some((name, full, drawn))
        });
        let venue_shown = venue.is_some();
        let gap = |part: Div, first: bool| {
            part.when(!first, |part| part.child(div().flex_none().w(px(PART_GAP))))
        };
        // A part's text, probed without the gap before it.
        let text = |name: &'static str, text: String| {
            div()
                .relative()
                .min_w_0()
                .child(div().truncate().child(text))
                .children(probe(paper_key, name))
        };
        let mut line = div()
            .flex()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .text_role(TextRole::Caption, cx)
            .text_color(cx.palette().text_secondary);
        let mut first = true;
        if let Some(authors) = self.authors {
            line = line.child(
                gap(div().flex().min_w_0(), first)
                    .when(venue_shown, |part| part.flex_none())
                    .child(text("authors", authors)),
            );
            first = false;
        }
        if let Some(year) = self.year {
            line = line.child(gap(div().flex().flex_none(), first).child(text("year", year)));
            first = false;
        }
        if let Some((name, full, drawn)) = venue {
            line = line.child(
                gap(div().flex().min_w_0(), first)
                    .when(drawn == Venue::Whole, |part| part.flex_none())
                    .child(
                        text("venue", name)
                            .id(child_id(row_id, "venue"))
                            .tooltip(tooltip(SharedString::from(full))),
                    ),
            );
            first = false;
        }
        if let Some(source) = self.source {
            line = line.child(gap(div().flex().min_w_0(), first).child(text("source", source)));
        }
        line
    }
}
