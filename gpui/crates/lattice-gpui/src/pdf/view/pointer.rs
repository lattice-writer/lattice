//! The pointer and the keys on the pages: a drag selects text, a Shift-click
//! or Shift-drag moves the selection's end and keeps its start, a click on a
//! link follows it, a double-click asks for the source line (reverse
//! SyncTeX), ⌘-wheel and a pinch zoom around the pointer, and the keys
//! scroll, copy the selection and open Find.

use lattice_core::latex::scroll_follow::Hand;

use super::*;
use futures::channel::oneshot;

/// Arrow keys scroll by this much.
pub(in crate::pdf) const LINE_SCROLL: f32 = 40.;

/// The characters a selection covers, page by page.
pub(super) type SelectedParts = Vec<(usize, Arc<PageText>, Range<usize>)>;

/// The parts as one stretch of text, what Find, notes and annotations match
/// on.
pub(super) fn joined(parts: &SelectedParts) -> String {
    let raw: Vec<String> = parts
        .iter()
        .map(|(_, text, range)| text.raw_text(range.clone()))
        .collect();
    copied(&raw.join("\n"))
}

impl PdfView {
    /// The sheet point under a window position.
    pub(super) fn sheet_point(&self, position: Point<Pixels>) -> (f32, f32) {
        let (scroll_x, scroll_y) = self.scroll_offset();
        (
            f32::from(position.x - self.viewport.origin.x) + scroll_x,
            f32::from(position.y - self.viewport.origin.y) + scroll_y,
        )
    }

    /// The caret nearest a window position: on the page under it, or the
    /// nearest page in the column, whose text must have been read.
    pub(super) fn caret_at(&self, position: Point<Pixels>) -> Option<(usize, usize)> {
        let (x, y) = self.sheet_point(position);
        let page = self.layout.page_near(x, y);
        let rect = self.layout.page(page)?;
        let text = self.pages.get(page)?.text.as_ref()?;
        let scale = self.layout.scale;
        let caret = text.caret_at((x - rect.x) / scale, (y - rect.y) / scale)?;
        Some((page, caret))
    }

    pub(in crate::pdf) fn on_sheet_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle, cx);
        self.dismiss_offer(cx);
        self.compound_press(event, cx);
        let (x, y) = self.sheet_point(event.position);
        let extended = self
            .selection
            .filter(|selection| event.modifiers.shift && !selection.is_empty());
        let at = self.layout.to_page(x, y);
        // A Shift-press beside the pages or between two still has a nearest
        // caret to extend to.
        if at.is_none() && extended.is_none() {
            self.selection = None;
            cx.notify();
            return;
        }
        if let Some((page, page_x, page_y)) = at
            && event.click_count == 2
        {
            // Reverse SyncTeX: the point, in PDF points from the page's
            // top-left corner.
            let round = |value: f32| (f64::from(value) * 1000.).round() / 1000.;
            let word = self
                .pages
                .get(page)
                .and_then(|page| page.text.as_ref())
                .and_then(|text| super::super::clicked_word::word_at(text, page_x, page_y));
            cx.emit(PdfViewEvent::SourceAt {
                page: page as u32 + 1,
                x: round(page_x),
                y: round(page_y),
                word,
                figure: event.modifiers.secondary(cx),
            });
            return;
        }
        // A link is followed when the press ends on it, as a click; a drag
        // that starts on one selects its text.
        self.pressed_link = at.and_then(|(page, x, y)| Some((page, self.link_at(page, x, y)?)));
        self.pressed_caret = self.caret_at(event.position);
        self.selection = match (extended, self.pressed_caret) {
            (Some(selection), caret) => Some(Selection {
                focus: caret.unwrap_or(selection.focus),
                ..selection
            }),
            (None, caret) => caret.map(|caret| Selection {
                anchor: caret,
                focus: caret,
            }),
        };
        self.selecting = self.selection.is_some();
        cx.notify();
    }

    pub(in crate::pdf) fn link_at(&self, page: usize, x: f32, y: f32) -> Option<LinkTarget> {
        let text = self.pages.get(page)?.text.as_ref()?;
        let link = text.links.iter().find(|link| link.contains(x, y))?;
        Some(link.target.clone())
    }

    pub(in crate::pdf) fn on_sheet_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.pressed_button.is_none() && !self.autoscrolling() {
            self.hover_citation(event.position, cx);
            self.hover_compound(event.position, cx);
            self.hover_note(event.position, cx);
        }
        if !self.selecting || event.pressed_button != Some(MouseButton::Left) {
            return;
        }
        if let Some(caret) = self.caret_at(event.position)
            && let Some(selection) = &mut self.selection
            && selection.focus != caret
        {
            selection.focus = caret;
            cx.notify();
        }
    }

    pub(in crate::pdf) fn on_sheet_mouse_up(
        &mut self,
        event: &MouseUpEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.compound_click(event, cx);
        self.selecting = false;
        let pressed = self.pressed_caret.take();
        let collapsed = self.selection.is_none_or(|selection| selection.is_empty());
        let unmoved = collapsed
            || self
                .selection
                .is_some_and(|selection| Some(selection.focus) == pressed);
        // Released on the link it was pressed on, without a drag: a click,
        // which a Shift held over an earlier selection does not change.
        let link = self
            .pressed_link
            .take()
            .filter(|(page, target)| {
                let (x, y) = self.sheet_point(event.position);
                unmoved
                    && self.layout.to_page(x, y).is_some_and(|(at, x, y)| {
                        at == *page && self.link_at(at, x, y).as_ref() == Some(target)
                    })
            })
            .map(|(_, target)| target);
        // The same holds for a note's highlight or pin.
        let on_note = unmoved
            && !collapsed
            && event.click_count == 1
            && self.note_at(event.position).is_some();
        if collapsed || link.is_some() || on_note {
            self.selection = None;
            cx.notify();
        } else {
            // A drag or a Shift-click that selected text offers Annotate.
            self.offer_annotate(cx);
        }
        if let Some(target) = link {
            self.follow(&target, cx);
            return;
        }
        // A click on a note's highlight or pin opens its card. A release on
        // the comment column reaches here too (`on_mouse_up_out`, the column
        // being outside the sheet or occluding it) and is not a click on the
        // pages: the column's cards act for themselves, and a click on its
        // ground, head or grip keeps the open card.
        if (collapsed || on_note)
            && event.click_count == 1
            && !self.on_column(event.position)
            && !self.on_note_card(event.position)
            && !self.on_note_preview(event.position)
        {
            self.click_note(event.position, cx);
        }
    }

    /// ⌘-wheel and Ctrl-wheel zoom around the pointer (`use-pdf-zoom.ts`):
    /// a trackpad's pixel deltas keep their 1:1 rate, a mouse notch is one
    /// step of about 5%.
    pub(in crate::pdf) fn on_zoom_wheel(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        let delta = match event.delta {
            ScrollDelta::Pixels(delta) => {
                let pixels = -f32::from(delta.y);
                if pixels.abs() < 50. {
                    pixels
                } else {
                    pixels.signum() * 5.
                }
            }
            ScrollDelta::Lines(lines) => -lines.y.signum() * 5.,
        };
        if delta == 0. {
            return;
        }
        let anchor = self.viewport_point(event.position);
        self.zoom_to(self.scale * (-delta * 0.01).exp(), Some(anchor), None, cx);
    }

    /// A trackpad pinch zooms around its centre.
    pub(in crate::pdf) fn on_pinch(&mut self, event: &PinchEvent, cx: &mut Context<Self>) {
        let anchor = self.viewport_point(event.position);
        self.zoom_to(self.scale * (1. + event.delta), Some(anchor), None, cx);
    }

    pub(super) fn viewport_point(&self, position: Point<Pixels>) -> (f32, f32) {
        (
            f32::from(position.x - self.viewport.origin.x),
            f32::from(position.y - self.viewport.origin.y),
        )
    }

    pub(in crate::pdf) fn on_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Keys typed into the toolbar's fields are theirs.
        if !self.focus_handle.is_focused(window) {
            return;
        }
        let keystroke = &event.keystroke;
        let modifiers = keystroke.modifiers;
        let (_, height) = self.viewport_size();
        let page = (height - LINE_SCROLL).max(LINE_SCROLL);
        let (x, y) = self.scroll_offset();
        self.before_hand();
        // In the book a scrolling key turns a spread, as the wheel does, and
        // ⌘↑ / ⌘↓ reach the first and the last spread.
        if !modifiers.secondary(cx)
            && !modifiers.alt
            && self.book_key(&keystroke.key, modifiers.shift, cx)
        {
            cx.stop_propagation();
            self.after_hand(Hand::Key, cx);
            return;
        }
        if modifiers.secondary(cx) && !modifiers.shift && !modifiers.alt {
            let last = self.pages.len().saturating_sub(1);
            match keystroke.key.as_str() {
                "up" if self.page_mode().spreads() => {
                    cx.stop_propagation();
                    self.go_to_page(0, cx);
                    self.after_hand(Hand::Key, cx);
                    return;
                }
                "down" if self.page_mode().spreads() => {
                    cx.stop_propagation();
                    self.go_to_page(last, cx);
                    self.after_hand(Hand::Key, cx);
                    return;
                }
                _ => {}
            }
        }
        let to = match keystroke.key.as_str() {
            "f" if modifiers.secondary(cx) && !modifiers.shift && !modifiers.alt => {
                cx.stop_propagation();
                self.focus_find(window, cx);
                return;
            }
            // ⌘X copies, as cut does on the read-only page.
            "c" | "x" if modifiers.secondary(cx) && !modifiers.shift && !modifiers.alt => {
                if self.selection.is_some() {
                    cx.stop_propagation();
                    self.copy_selection(cx);
                }
                return;
            }
            "escape" if self.selection.is_some() => {
                cx.stop_propagation();
                self.selection = None;
                self.dismiss_offer(cx);
                cx.notify();
                return;
            }
            // ⌘↑ and ⌘↓: the top and the end, as WebKit scrolls.
            "up" if modifiers.secondary(cx) && !modifiers.shift && !modifiers.alt => (x, 0.),
            "down" if modifiers.secondary(cx) && !modifiers.shift && !modifiers.alt => {
                (x, self.layout.height)
            }
            _ if modifiers.secondary(cx) || modifiers.alt => return,
            "down" => (x, y + LINE_SCROLL),
            "up" => (x, y - LINE_SCROLL),
            "right" => (x + LINE_SCROLL, y),
            "left" => (x - LINE_SCROLL, y),
            "pagedown" => (x, y + page),
            "pageup" => (x, y - page),
            "space" if modifiers.shift => (x, y - page),
            "space" => (x, y + page),
            "home" => (x, 0.),
            "end" => (x, self.layout.height),
            _ => return,
        };
        cx.stop_propagation();
        self.set_scroll(to, cx);
        // After the move: the reader's own scroll (`follow.rs`).
        self.after_hand(Hand::Key, cx);
        cx.notify();
    }

    /// Puts the selection's paragraphs (`copy_text`) on the clipboard, once
    /// the pages it takes its words from have been read.
    pub fn copy_selection(&mut self, cx: &mut Context<Self>) {
        let Some(parts) = self.selected_parts_task(cx) else {
            return;
        };
        let document = self.word_pages_task(cx);
        cx.spawn(async move |_, cx| {
            let (parts, document) = (parts.await, document.await);
            let parts: Vec<_> = parts
                .into_iter()
                .map(|(_, text, range)| (text, range))
                .collect();
            let text = cx
                .background_spawn(async move { copy_text(&parts, &document) })
                .await;
            if !text.is_empty() {
                cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_string(text)));
            }
        })
        .detach();
    }

    /// The selection as one stretch of text, what Find, notes and
    /// annotations match on.
    pub fn selected_text_task(&mut self, cx: &mut Context<Self>) -> Option<Task<String>> {
        let parts = self.selected_parts_task(cx)?;
        Some(cx.background_spawn(async move { joined(&parts.await) }))
    }

    pub(super) fn selected_parts_task(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Option<Task<SelectedParts>> {
        let selection = self.selection.filter(|selection| !selection.is_empty())?;
        let engine = self.engine.clone().ok()?;
        let doc = self.doc?;
        let generation = self.document.as_ref()?.info.generation;
        let ((from, _), (to, _)) = selection.ordered();
        let to = to.min(self.pages.len().checked_sub(1)?);
        let texts = self.page_texts(&engine, doc, generation, from..to + 1);
        Some(cx.background_spawn(async move {
            let mut parts = Vec::new();
            for (page, text) in texts {
                let Some(text) = text.read().await else {
                    continue;
                };
                if let Some(range) = selection.range_on(page, text.chars.len()) {
                    parts.push((page, text, range));
                }
            }
            parts
        }))
    }

    /// The pages whose words say how a copied line-end hyphen is read: the
    /// whole paper, or in a book only those around the selection, so that
    /// ⌘C does not wait on hundreds of pages.
    fn word_pages_task(&mut self, cx: &mut Context<Self>) -> Task<Vec<Arc<PageText>>> {
        const WHOLE: usize = 100;
        const AROUND: usize = 20;
        let texts = match (
            self.selection,
            self.engine.clone(),
            self.doc,
            &self.document,
        ) {
            (Some(selection), Ok(engine), Some(doc), Some(document)) => {
                let count = self.pages.len();
                let pages = if count <= WHOLE {
                    0..count
                } else {
                    let ((from, _), (to, _)) = selection.ordered();
                    from.saturating_sub(AROUND)..(to + AROUND + 1).min(count)
                };
                self.page_texts(&engine, doc, document.info.generation, pages)
            }
            _ => Vec::new(),
        };
        cx.background_spawn(async move {
            let mut pages = Vec::new();
            for (_, text) in texts {
                pages.extend(text.read().await);
            }
            pages
        })
    }

    /// Each of `pages`' text, the engine asked for those not yet at hand.
    fn page_texts(
        &self,
        engine: &PdfEngine,
        doc: DocId,
        generation: u64,
        pages: Range<usize>,
    ) -> Vec<(usize, PageRead)> {
        pages
            .map(|page| {
                let text = match &self.pages[page].text {
                    Some(text) if self.pages[page].text_generation == generation => {
                        PageRead::Held(text.clone())
                    }
                    _ => PageRead::Asked(engine.text(doc, generation, page)),
                };
                (page, text)
            })
            .collect()
    }

    /// Select from caret `from` to caret `to` (page, caret), as a drag would.
    pub fn select(&mut self, from: (usize, usize), to: (usize, usize), cx: &mut Context<Self>) {
        self.selection = Some(Selection {
            anchor: from,
            focus: to,
        });
        cx.notify();
    }

    /// The selection's first page and an identity that changes with it,
    /// while there is one: what the Agent's context watches.
    pub fn selection_mark(&self) -> Option<(usize, String)> {
        let selection = self.selection.filter(|selection| !selection.is_empty())?;
        Some((selection.ordered().0.0, format!("{selection:?}")))
    }

    pub fn has_selection(&self) -> bool {
        self.selection
            .is_some_and(|selection| !selection.is_empty())
    }
}

/// A page's text, held or still being read.
enum PageRead {
    Held(Arc<PageText>),
    Asked(oneshot::Receiver<anyhow::Result<Arc<PageText>>>),
}

impl PageRead {
    /// `None` when the page cannot be read.
    async fn read(self) -> Option<Arc<PageText>> {
        match self {
            Self::Held(text) => Some(text),
            Self::Asked(reading) => reading.await.ok()?.ok(),
        }
    }
}
