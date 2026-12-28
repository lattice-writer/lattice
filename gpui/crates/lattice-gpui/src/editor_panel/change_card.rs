//! The card over a tracked change, the writer's own or a co-author's: who and
//! when, the change drawn as it is in the text, and Accept and Reject.

use gpui::{
    App, Div, HighlightStyle, Hsla, InteractiveElement as _, ParentElement as _, SharedString,
    Stateful, StrikethroughStyle, Styled as _, StyledText, div, prelude::FluentBuilder as _, px,
};
use lattice_editor::tracked;
use lattice_i18n::t;
use lattice_ui::{
    ActiveLattice as _, Elevation, Icon,
    components::{Button, ButtonSize, ButtonVariant},
};

/// One change as its card says it.
pub(super) struct ChangeEntry {
    /// The author's colour; the accent for the writer's own.
    pub dot: Hsla,
    pub author: SharedString,
    pub age: Option<SharedString>,
    pub removed: String,
    pub added: String,
}

/// The card's ground, holding one entry or several.
pub(super) fn card(id: &'static str, cx: &App) -> Stateful<Div> {
    let palette = cx.palette();
    div()
        .id(id)
        .flex()
        .flex_col()
        .gap(px(8.))
        .max_w(px(340.))
        .p(px(12.))
        .rounded(px(10.))
        .bg(palette.raised)
        .shadow(Elevation::Popover.shadows(palette))
        .text_color(palette.text)
        .font_family(cx.lattice().fonts.ui.clone())
        .text_size(px(13.))
        .line_height(px(18.))
}

/// Accept and Reject as every change card draws them.
pub(super) fn actions(
    accept: impl Into<gpui::ElementId>,
    reject: impl Into<gpui::ElementId>,
) -> (Button, Button) {
    (
        Button::new(accept, t!("Accept"))
            .variant(ButtonVariant::Tinted)
            .size(ButtonSize::Compact)
            .icon(Icon::CHECK),
        Button::new(reject, t!("Reject"))
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::Compact)
            .icon(Icon::X),
    )
}

/// One change: author row, the change, the two buttons.
pub(super) fn entry(change: ChangeEntry, buttons: (Button, Button), cx: &App) -> Div {
    let palette = cx.palette();
    let head = div()
        .flex()
        .items_center()
        .gap(px(6.))
        .child(div().size(px(8.)).rounded_full().flex_none().bg(change.dot))
        .child(
            div()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(change.author),
        )
        .when_some(change.age, |this, age| {
            this.child(
                div()
                    .ml_auto()
                    .text_size(px(11.))
                    .text_color(palette.text_secondary)
                    .child(age),
            )
        });
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(head)
        .child(
            div()
                .whitespace_normal()
                .line_height(px(20.))
                .line_clamp(4)
                .child(drawn(&change.removed, &change.added, cx)),
        )
        .child(div().flex().gap(px(6.)).child(buttons.0).child(buttons.1))
}

/// The old words struck through on red, then the new on green; a change of
/// nothing but spaces or line breaks reads "(no text)".
fn drawn(removed: &str, added: &str, cx: &App) -> StyledText {
    let palette = cx.palette();
    let colors = tracked::colors(palette, false);
    let mut text = String::new();
    let mut runs = Vec::new();
    let mut push = |part: &str, style: HighlightStyle| {
        if part.is_empty() {
            return;
        }
        if !text.is_empty() {
            text.push(' ');
        }
        let start = text.len();
        text.push_str(part);
        let words = tracked::words(part);
        runs.push((start + words.start..start + words.end, style));
    };
    push(
        removed.trim(),
        HighlightStyle {
            color: Some(palette.text_secondary),
            background_color: Some(colors.delete),
            strikethrough: Some(StrikethroughStyle {
                thickness: tracked::STRIKE,
                color: Some(colors.strike),
            }),
            ..HighlightStyle::default()
        },
    );
    push(
        added.trim(),
        HighlightStyle {
            background_color: Some(colors.insert),
            ..HighlightStyle::default()
        },
    );
    if text.is_empty() {
        text = t!("(no text)").to_string();
        runs.push((
            0..text.len(),
            HighlightStyle {
                color: Some(palette.text_secondary),
                ..HighlightStyle::default()
            },
        ));
    }
    StyledText::new(text).with_highlights(runs)
}
