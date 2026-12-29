//! Selecting the PDF's text with native drags and copying it.

use std::time::Duration;

use anyhow::Result;
use gpui::{
    AsyncApp, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, PlatformInput, Point,
};
use serde_json::json;

use super::super::Steps;
use crate::{native, scenario::Run};

impl Run {
    pub(super) async fn select_and_copy(&self, cx: &mut AsyncApp, steps: &mut Steps) -> Result<()> {
        self.wait_view(cx, 10, |view, _| view.page_text(0).is_some())
            .await;
        let (text, page, drawn) = cx.update(|cx| {
            let view = self.live_view_of(cx).read(cx);
            (view.page_text(0), view.current_page(), view.stats().clone())
        });
        let Some(text) = text else {
            let drawing = self.drawing(cx).await;
            steps.check(
                "PDF: a drag selects text and ⌘C / Ctrl+C copies it",
                false,
                json!({
                    "text_read": false,
                    "page": page,
                    "stats": format!("{drawn:?}"),
                    "drawing": drawing,
                }),
            );
            return Ok(());
        };
        let chars: String = text.chars.iter().map(|ch| ch.ch).collect();
        let sentence = "Selectable sentence here.";
        // A first page without the sentence is not the supplement's: its
        // build failed, and the live PDF is still main.tex's. This step fails
        // with the rest, and the module goes on rather than stopping here.
        let Some(start) = chars
            .find(sentence)
            .map(|byte| chars[..byte].chars().count())
        else {
            let live = cx.update(|cx| self.shell.read(cx).live_document().map(str::to_string));
            steps.check(
                "PDF: a drag selects text and ⌘C / Ctrl+C copies it",
                false,
                json!({
                    "sentence_on_page_1": false,
                    "live": live,
                    "page_1": chars.chars().take(80).collect::<String>(),
                }),
            );
            return Ok(());
        };
        let end = start + sentence.chars().count() - 1;
        let (first, last) = (text.chars[start], text.chars[end]);
        // The last letter of "Selectable".
        let word = text.chars[start + "Selectable".len() - 1];
        let points = cx.update(|cx| {
            let view = self.live_view_of(cx);
            let view = view.read(cx);
            (
                view.window_point(0, first.x0 + 0.5, (first.y0 + first.y1) / 2.),
                view.window_point(0, last.x1 - 0.5, (last.y0 + last.y1) / 2.),
                view.window_point(0, word.x1 - 0.5, (word.y0 + word.y1) / 2.),
            )
        });
        let (Some(from), Some(to), Some(word_end)) = points else {
            steps.check(
                "PDF: a drag selects text and ⌘C / Ctrl+C copies it",
                false,
                json!({}),
            );
            return Ok(());
        };
        let native = self.native(cx)?;
        native::send_mouse(native, native::Mouse::Down, from)?;
        self.real_time(cx, Duration::from_millis(40), "mouse press held")
            .await;
        for step in 1..=8 {
            let t = step as f32 / 8.;
            let point = gpui::point(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t);
            native::send_mouse(native, native::Mouse::Dragged, point)?;
            self.real_time(cx, Duration::from_millis(20), "drag step spacing")
                .await;
        }
        native::send_mouse(native, native::Mouse::Up, to)?;
        self.flushed(cx).await;
        let selected = cx.update(|cx| self.live_view_of(cx).read(cx).has_selection());
        self.press(cx, 'c', true).await?;
        let copied = self
            .wait_for(cx, Duration::from_secs(5), |_, cx| {
                cx.read_from_clipboard()
                    .and_then(|item| item.text())
                    .is_some_and(|text| text == sentence)
            })
            .await;
        let clipboard = cx.update(|cx| cx.read_from_clipboard().and_then(|item| item.text()));
        steps.check(
            "PDF: a drag selects text and ⌘C / Ctrl+C copies it",
            selected && copied,
            json!({ "selected": selected, "clipboard": clipboard }),
        );
        // The ask: a Shift-click moves the selection's end, shorter or longer,
        // and keeps the start the drag gave it.
        let mut seen = Vec::new();
        for (point, expected) in [(word_end, "Selectable"), (to, sentence)] {
            self.shift_click(cx, point)?;
            self.flushed(cx).await;
            self.press(cx, 'c', true).await?;
            let copied = self
                .wait_for(cx, Duration::from_secs(5), |_, cx| {
                    cx.read_from_clipboard()
                        .and_then(|item| item.text())
                        .is_some_and(|text| text == expected)
                })
                .await;
            let clipboard = cx.update(|cx| cx.read_from_clipboard().and_then(|item| item.text()));
            seen.push((copied, clipboard));
        }
        steps.check(
            "PDF: a Shift-click shortens or extends the selection from where it started",
            seen.iter().all(|(copied, _)| *copied),
            json!({ "clipboards": seen }),
        );
        self.actions_follow_across_pages(cx, steps).await
    }

    /// The ask: a selection extended onto other pages offers Annotate by the
    /// end just moved, in view, not on the page it started on. Forward onto
    /// page 6, far enough that page 1's text is let go, then backward from
    /// there to page 2.
    async fn actions_follow_across_pages(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
    ) -> Result<()> {
        let view = cx.update(|cx| self.live_view_of(cx));
        let mut seen = Vec::new();
        let mut near = true;
        for page in [5, 1] {
            // Backward needs a start further on than where it ends: a fresh
            // selection on page 6.
            if page == 1 {
                let Some((from, to)) =
                    cx.update(|cx| view.read(cx).text_span_points(5, "zebracorn"))
                else {
                    near = false;
                    break;
                };
                self.select_pdf_words(cx, from, to)?;
                self.flushed(cx).await;
            }
            self.with_view(cx, move |view, _, cx| view.go_to_page(page, cx))?;
            self.wait_view(cx, 10, move |view, _| view.page_text(page).is_some())
                .await;
            self.next_frame(cx).await;
            let Some((_, at)) = cx.update(|cx| view.read(cx).text_span_points(page, "zebracorn"))
            else {
                near = false;
                break;
            };
            self.shift_click(cx, at)?;
            let offered = self
                .wait_for(cx, Duration::from_secs(5), |_, cx| {
                    view.read(cx).offer_shown()
                })
                .await;
            let (center, bounds) = cx.update(|cx| {
                let view = view.read(cx);
                (view.annotate_offer_center(), view.viewport_bounds())
            });
            let drop = center.map(|center| f32::from(center.y - at.y));
            near &= offered
                && center.is_some_and(|center| bounds.contains(&center))
                && drop.is_some_and(|drop| drop > 0. && drop < 48.);
            seen.push(json!({ "page": page, "offered": offered, "drop": drop }));
        }
        steps.check(
            "PDF: a selection extended onto other pages offers Annotate by the end just moved",
            near,
            json!({ "seen": seen }),
        );
        self.with_view(cx, |view, _, cx| view.go_to_page(0, cx))?;
        self.flushed(cx).await;
        Ok(())
    }

    fn shift_click(&self, cx: &mut AsyncApp, position: Point<Pixels>) -> Result<()> {
        let modifiers = Modifiers {
            shift: true,
            ..Modifiers::default()
        };
        for input in [
            PlatformInput::MouseDown(MouseDownEvent {
                button: MouseButton::Left,
                position,
                modifiers,
                click_count: 1,
                first_mouse: false,
            }),
            PlatformInput::MouseUp(MouseUpEvent {
                button: MouseButton::Left,
                position,
                modifiers,
                click_count: 1,
            }),
        ] {
            self.with_window(cx, move |_, window, cx| {
                window.dispatch_event(input, cx);
            })?;
        }
        Ok(())
    }
}
