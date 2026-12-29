//! The Annotate button: once a drag has selected text on a page, it stands
//! under the selection's end (over several pages, under the line at the end
//! just moved, kept in view). A press anywhere else, a scroll, a zoom, a new
//! copy of the PDF or Escape takes it away. A PDF that takes no notes offers
//! the selection to its host instead.

use gpui::{
    AnyElement, Bounds, InteractiveElement as _, IntoElement as _, ParentElement as _, Pixels,
    Point, StatefulInteractiveElement as _, Styled as _, div, px,
};
use lattice_i18n::t;
use lattice_ui::{
    ActiveLattice as _, Elevation, Icon, TextRole, TextRoleStyle as _,
    components::{PopFrom, pop_in},
    tokens::SPACING_4,
};

use super::{super::pointer::joined, super::*, Selected};

/// The offer's gap under the selection's last line.
const OFFER_GAP: f32 = 4.;
/// The offer's height (`--control-height-compact`).
const OFFER_HEIGHT: f32 = 24.;
/// How much of the ink deepens the offer under the pointer
/// (`.pdf-annotate-offer:hover`: the raised surface mixed 92% with the ink).
const OFFER_HOVER_INK: f32 = 0.08;

/// The offer's fill at rest and under the pointer. The offer is the surface
/// itself, over the page's words, so both are opaque: `palette.hover` is a
/// 5% wash meant to lie over a surface, and in its place the page showed
/// through the hovered pill.
fn offer_fills(palette: &lattice_ui::Palette) -> (gpui::Hsla, gpui::Hsla) {
    (
        palette.raised,
        palette.ink_on(OFFER_HOVER_INK, palette.raised_srgb),
    )
}

/// Annotate, for the copy, zoom and scroll it was measured in.
pub(super) struct Offer {
    pub(super) selected: Selected,
    generation: u64,
    scale: f32,
    scroll: (f32, f32),
}

impl PdfView {
    /// Offer a drag's selection to the host (`SelectionOffered`) rather
    /// than Annotate, as the paper reader does with Copy source link and
    /// Add to note (`paper-selection-actions.tsx`); a PDF that takes notes
    /// keeps Annotate.
    pub fn set_offers_selection(&mut self, offers: bool) {
        self.annotating.for_host = offers;
    }

    /// The selection is offered to the host rather than annotated.
    fn offers_to_host(&self) -> bool {
        self.annotating.for_host && !self.annotatable()
    }

    /// A drag that selected text ended: offer Annotate where it ends, once
    /// the selection's text is read.
    pub(in crate::pdf) fn offer_annotate(&mut self, cx: &mut Context<Self>) {
        self.dismiss_offer(cx);
        if !self.annotatable() && !self.offers_to_host() {
            return;
        }
        let (Some(selection), Some(document)) = (
            self.selection.filter(|selection| !selection.is_empty()),
            &self.document,
        ) else {
            return;
        };
        let generation = document.info.generation;
        // Read with the selection's parts: a long selection's first page has
        // let its text go by now.
        let Some(reading) = self.selected_parts_task(cx) else {
            return;
        };
        let (scale, scroll) = (self.layout.scale, self.scroll_offset());
        let asked = self.annotating.asked;
        cx.spawn(async move |this, cx| {
            let (parts, text) = cx
                .background_spawn(async move {
                    let parts = reading.await;
                    let text = joined(&parts);
                    (parts, text)
                })
                .await;
            this.update(cx, |this, cx| {
                let text = text.trim();
                if this.annotating.asked != asked || text.is_empty() {
                    return;
                }
                let Some((page, first, range)) = parts.first() else {
                    return;
                };
                let page = *page;
                let rects = first.highlight(range.clone());
                let (Some(&[x0, y0, x1, y1]), Some(&(width, _))) =
                    (rects.first(), this.page_sizes().get(page))
                else {
                    return;
                };
                let far = (selection.anchor.0 != selection.focus.0)
                    .then(|| {
                        let forward = selection.focus > selection.anchor;
                        let (page, text, range) = if forward {
                            parts.last()?
                        } else {
                            parts.first()?
                        };
                        let rects = text.highlight(range.clone());
                        let line = if forward { rects.last() } else { rects.first() };
                        Some((*page, *line?))
                    })
                    .flatten();
                // The host names the passage by words found once on its page.
                let page_text = this
                    .offers_to_host()
                    .then(|| first.raw_text(0..first.chars.len()));
                let selected = Selected {
                    page,
                    rects,
                    text: text.to_string(),
                    point: (x0 + (x1 - x0).min(0.02 * width), (y0 + y1) / 2.),
                    far,
                };
                let end = selected.offer_line().and_then(|(page, [x0, y0, x1, y1])| {
                    this.page_box_on_window(page, (x0, y0, x1, y1))
                });
                this.annotating.offer = Some(Offer {
                    selected,
                    generation,
                    scale,
                    scroll,
                });
                if let (Some(page_text), Some(end)) = (page_text, end) {
                    cx.emit(PdfViewEvent::SelectionOffered(Some(OfferedSelection {
                        page,
                        text: text.to_string(),
                        page_text,
                        end,
                    })));
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Take Annotate away (and any answer still coming for it).
    pub(in crate::pdf) fn dismiss_offer(&mut self, cx: &mut Context<Self>) {
        self.annotating.asked += 1;
        if self.annotating.offer.take().is_some() {
            if self.offers_to_host() {
                cx.emit(PdfViewEvent::SelectionOffered(None));
            }
            cx.notify();
        }
    }

    /// Whether Annotate shows (also for a scenario).
    pub fn offer_shown(&self) -> bool {
        self.annotating.offer.is_some()
    }

    /// Before a frame: a scroll, a zoom or a new copy of the PDF takes the
    /// offer away.
    pub(in crate::pdf) fn retire_offer(&mut self, cx: &mut Context<Self>) {
        let generation = self
            .document
            .as_ref()
            .map(|document| document.info.generation);
        let stale = self.annotating.offer.as_ref().is_some_and(|offer| {
            Some(offer.generation) != generation
                || offer.scale != self.layout.scale
                || offer.scroll != self.scroll_offset()
        });
        if stale {
            self.dismiss_offer(cx);
        }
    }

    /// How far Annotate moves from under `line` to stay in the view after a
    /// selection over several pages; one page's keeps its place.
    fn offer_shift(&self, selected: &Selected, line: Bounds<Pixels>) -> Point<Pixels> {
        if selected.far.is_none() {
            return Point::default();
        }
        let top = line.bottom() + px(OFFER_GAP);
        let kept_top = top
            .min(self.viewport.bottom() - px(OFFER_HEIGHT + OFFER_GAP))
            .max(self.viewport.top());
        let kept_right = line.right().min(self.viewport.right() - px(OFFER_GAP));
        gpui::point(kept_right - line.right(), kept_top - top)
    }

    /// Annotate on `page`, under the selection's end, its right edge at the
    /// line's.
    pub(in crate::pdf) fn annotate_offer(
        &self,
        page: usize,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let offer = self.annotating.offer.as_ref()?;
        let (at, [x0, y0, x1, y1]) = offer.selected.offer_line()?;
        if at != page || self.offers_to_host() {
            return None;
        }
        let &(width, _) = self.page_sizes().get(page)?;
        let line = self.page_box_on_window(page, (x0, y0, x1, y1))?;
        let shift = self.offer_shift(&offer.selected, line);
        let scale = self.layout.scale;
        let palette = cx.palette().clone();
        let (rest, hovered) = offer_fills(&palette);
        let button = div()
            .id("pdf-annotate-offer")
            .flex()
            .items_center()
            .gap(px(4.))
            .h(px(OFFER_HEIGHT))
            .px(SPACING_4)
            .rounded_full()
            .bg(rest)
            .shadow(Elevation::Popover.shadows(&palette))
            .text_color(palette.text)
            .text_role(TextRole::BodyCompact, cx)
            .whitespace_nowrap()
            .cursor_pointer()
            .hover(move |this| this.bg(hovered))
            // The press keeps the selection, and its release offers nothing.
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_up(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, _, window, cx| {
                if let Some(offer) = this.annotating.offer.take() {
                    this.open_composer(offer.selected, None, window, cx);
                }
            }))
            .child(Icon::MESSAGE_SQUARE_TEXT.element(px(13.), palette.text_secondary))
            .child(t!("Annotate"));
        Some(
            div()
                .absolute()
                .right(px((width - x1) * scale) - shift.x)
                .top(px(y1 * scale + OFFER_GAP) + shift.y)
                .child(pop_in("pdf-annotate-offer-in", PopFrom::Above, button))
                .into_any_element(),
        )
    }

    /// Where Annotate stands on the window, for a scenario.
    pub fn annotate_offer_center(&self) -> Option<Point<Pixels>> {
        let offer = self.annotating.offer.as_ref()?;
        let (page, [x0, y0, x1, y1]) = offer.selected.offer_line()?;
        let line = self.page_box_on_window(page, (x0, y0, x1, y1))?;
        let shift = self.offer_shift(&offer.selected, line);
        Some(gpui::point(
            line.right() + shift.x - px(12.),
            line.bottom() + shift.y + px(OFFER_GAP + OFFER_HEIGHT / 2.),
        ))
    }

    /// Annotate's fill at rest and under the pointer, for a scenario.
    #[cfg(all(target_os = "macos", feature = "offscreen-shots"))]
    pub fn annotate_offer_fills(&self, cx: &App) -> (gpui::Hsla, gpui::Hsla) {
        offer_fills(cx.palette())
    }
}

#[cfg(test)]
mod tests {
    use lattice_ui::{Accent, Appearance, Palette, Tint};

    use super::*;

    #[test]
    fn the_offer_is_an_opaque_surface_at_rest_and_under_the_pointer() {
        for appearance in [Appearance::Light, Appearance::Dark] {
            for tint in Tint::ALL {
                let palette = Palette::new(appearance, tint, Accent::Graphite);
                let (rest, hovered) = offer_fills(&palette);
                assert_eq!(rest.a, 1., "{appearance:?} {tint:?} at rest");
                assert!(
                    hovered.a > 0.999,
                    "{appearance:?} {tint:?} hovered: {hovered:?}"
                );
                let (rest, hovered) = (gpui::Rgba::from(rest), gpui::Rgba::from(hovered));
                let apart = (rest.r - hovered.r)
                    .abs()
                    .max((rest.g - hovered.g).abs())
                    .max((rest.b - hovered.b).abs());
                assert!(
                    apart > 10. / 255.,
                    "{appearance:?} {tint:?}: hover reads as rest"
                );
            }
        }
    }
}
