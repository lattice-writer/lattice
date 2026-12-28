//! The overlay over the editor: gutter marks, remote carets and the inline
//! texts' strikes and tints painted in the editor's coordinates, and the
//! pointer reported to the hover cards.

use std::{collections::HashMap, time::Instant};

use gpui::{
    App, Bounds, Context, DispatchPhase, Hitbox, MouseMoveEvent, Pixels, Point, SharedString,
    TextRun, Window, point, px, size,
};
use language::{BufferSnapshot, ToOffset as _, ToPoint as _};

use super::LatticeEditor;
use crate::{
    geometry::{self, Frame},
    gutter, inline_texts, remote_cursors, tracked,
};

/// An inline text's room on one display row.
pub(super) struct InlineRow {
    pub top: Pixels,
    pub left: Pixels,
    pub right: Pixels,
    /// The room starts on this row.
    pub first: bool,
    pub from: editor::DisplayPoint,
    pub to: editor::DisplayPoint,
}

/// An inline text and where it stands this frame.
pub(super) struct InlinePlace {
    pub layer: &'static str,
    pub offset: usize,
    pub item: inline_texts::InlineText,
    pub rows: Vec<InlineRow>,
}

/// Draw the words of an inline text's row again in `color`, over Zed's inlay.
fn paint_again(
    row: &InlineRow,
    color: gpui::Hsla,
    style: &gpui::TextStyle,
    frame: &Frame,
    window: &mut Window,
    cx: &mut App,
) {
    let line = frame.display().display_snapshot.line(row.from.row());
    let Some(words) = line.get(row.from.column() as usize..row.to.column() as usize) else {
        return;
    };
    let run = TextRun {
        len: words.len(),
        font: style.font(),
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let shaped = window.text_system().shape_line(
        SharedString::from(words.to_string()),
        style.font_size.to_pixels(window.rem_size()),
        &[run],
        None,
    );
    shaped
        .paint(
            point(row.left, row.top),
            frame.line_height,
            gpui::TextAlign::Left,
            None,
            window,
            cx,
        )
        .ok();
}

/// What the overlay painted last frame, for the pointer and for scripted
/// checks.
#[derive(Clone, Debug, Default)]
pub struct Painted {
    /// The editor element's bounds.
    pub bounds: Option<Bounds<Pixels>>,
    pub line_height: Option<Pixels>,
    /// Each gutter mark drawn: its layer, buffer row and bounds.
    pub gutter: Vec<(&'static str, u32, Bounds<Pixels>)>,
    /// Each remote caret drawn: its id, bar, tag, the area that shows its
    /// tag on hover, the tag's opacity and whether the tag is below the
    /// caret.
    pub cursors: Vec<PaintedCursor>,
    /// The open hover card's bounds, once it has been laid out.
    pub card: Option<Bounds<Pixels>>,
    /// The whole view's bounds: the editor with its gutter.
    pub view: Option<Bounds<Pixels>>,
    /// The caret card's bounds, once it has been laid out.
    pub caret_card: Option<Bounds<Pixels>>,
    /// Each inline text drawn: its layer, buffer offset and bounds, once for
    /// each display row it takes.
    pub inline: Vec<(&'static str, usize, Bounds<Pixels>)>,
}

#[derive(Clone, Debug)]
pub struct PaintedCursor {
    pub id: SharedString,
    pub bar: Bounds<Pixels>,
    pub label: Bounds<Pixels>,
    pub hover: Bounds<Pixels>,
    pub label_opacity: f32,
    pub label_below: bool,
}

impl LatticeEditor {
    /// The caret rectangle before `offset`, in window coordinates, as of the
    /// last frame's layout.
    pub fn offset_bounds(
        &self,
        offset: usize,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Bounds<Pixels>> {
        let bounds = self.painted.borrow().bounds?;
        let text = self.buffer.read(cx).snapshot();
        geometry::caret_rect(&self.editor, &text, offset, bounds, window, cx)
    }

    /// The top of the display row buffer `row` starts on, in window
    /// coordinates (block widgets above it push it down).
    pub fn line_top(&self, row: u32, window: &mut Window, cx: &mut App) -> Option<Pixels> {
        let bounds = self.painted.borrow().bounds?;
        Frame::read(&self.editor, bounds, window, cx).map(|frame| frame.row_top(row))
    }

    /// Paint gutter marks and remote carets, record where they went, and
    /// follow the pointer for hover cards and caret tags.
    pub(super) fn paint_overlay(
        &mut self,
        bounds: Bounds<Pixels>,
        hitbox: &Hitbox,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The pointer: hover cards and caret tags. A listener for the
        // window, so the editor's own hitboxes need not let anything through;
        // the hitbox says whether something above the editor has the pointer.
        // Registered every frame, before the early return below: the text's
        // hover cards need it in an editor with no gutter marks or carets.
        let hitbox = hitbox.clone();
        let this = cx.weak_entity();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble {
                return;
            }
            let over = hitbox.is_hovered(window);
            let position = event.position;
            this.update(cx, |this, cx| {
                if over {
                    this.update_hovered_cursor(position, cx);
                    this.pointer_moved(position, window, cx);
                } else {
                    if this.hovered_cursor.take().is_some() {
                        cx.notify();
                    }
                    this.pointer_left(cx);
                }
            })
            .ok();
        });

        // The text's frame is the editor element's; gutter marks stand in the
        // view's left edge, in the gutter.
        let view = bounds;
        let bounds = self.editor_bounds(view).unwrap_or(view);
        let mut painted = Painted {
            bounds: Some(bounds),
            view: Some(view),
            card: self.painted.borrow().card,
            caret_card: self.painted.borrow().caret_card,
            ..Painted::default()
        };
        // Most frames have nothing to paint here: leave the editor's layout
        // unread (it costs a display snapshot) while scrolling plain text.
        let has_overlay =
            !self.gutter.is_empty() || !self.cursors.is_empty() || !self.inline.is_empty();
        let frame = has_overlay
            .then(|| Frame::read(&self.editor, bounds, window, cx))
            .flatten();
        let Some(frame) = frame else {
            *self.painted.borrow_mut() = painted;
            return;
        };
        painted.line_height = Some(frame.line_height);
        let text = self.buffer.read(cx).snapshot();
        // A pin stands inside the gutter's end; the editor's ground rings it.
        let gutter_end = view.left() + self.gutter_layout.map_or(px(0.), |layout| layout.width());
        let ground = {
            use lattice_ui::ActiveLattice as _;
            let app: &App = cx;
            app.palette().editor
        };
        window.with_content_mask(Some(gpui::ContentMask { bounds: view }), |window| {
            for (layer, marks) in &self.gutter {
                for anchored in marks {
                    let row = anchored.anchor.to_point(&text).row;
                    let top = frame.row_top(row);
                    if !frame.shows_row(top) {
                        continue;
                    }
                    let mark_bounds = match &anchored.mark.shape {
                        gutter::GutterShape::Pin { label, size, .. } => gutter::pin_bounds(
                            label,
                            *size,
                            gutter_end,
                            top,
                            frame.line_height,
                            window,
                            cx,
                        ),
                        gutter::GutterShape::Dot => {
                            gutter::mark_bounds(view.left(), top, frame.line_height)
                        }
                    };
                    gutter::paint(
                        &anchored.mark.shape,
                        mark_bounds,
                        anchored.mark.color,
                        ground,
                        window,
                        cx,
                    );
                    painted.gutter.push((layer, row, mark_bounds));
                }
            }
            if !self.inline.is_empty() {
                let (_, font_size) = super::gutter_column::buffer_font(cx);
                let style = self
                    .editor
                    .update(cx, |editor, cx| editor.style(cx).text.clone());
                for place in self.inline_places(&frame, &text, bounds, window, cx) {
                    let shown: Vec<&InlineRow> = place
                        .rows
                        .iter()
                        .filter(|row| frame.shows_row(row.top))
                        .collect();
                    if let inline_texts::InlineLook::Removed { strike, ink, .. } = place.item.look {
                        if let Some(ink) = ink {
                            for row in &shown {
                                paint_again(row, ink, &style, &frame, window, cx);
                            }
                        }
                        let rows = super::bands::word_rows(
                            &place.rows,
                            &place.item.text,
                            &style,
                            px(0.),
                            px(0.),
                            window,
                            cx,
                        );
                        for row in rows.iter().filter(|row| frame.shows_row(row.top)) {
                            window.paint_quad(gpui::fill(
                                Bounds {
                                    origin: point(
                                        row.left,
                                        row.top + (frame.line_height - tracked::STRIKE) / 2.,
                                    ),
                                    size: size(row.right - row.left, tracked::STRIKE),
                                },
                                strike,
                            ));
                        }
                    }
                    for row in shown {
                        let drawn = inline_texts::paint(
                            row.left,
                            row.top,
                            row.right - row.left,
                            frame.line_height,
                            font_size,
                            row.first,
                            &place.item,
                            window,
                        );
                        painted.inline.push((place.layer, place.offset, drawn));
                    }
                }
            }
            let mut animating = false;
            let now = Instant::now();
            for anchored in &self.cursors {
                let offset = anchored.anchor.to_offset(&text);
                let Some(caret) =
                    geometry::caret_rect(&self.editor, &text, offset, bounds, window, cx)
                else {
                    continue;
                };
                if !frame.shows_row(caret.top()) {
                    continue;
                }
                let hovered = self.hovered_cursor.as_ref() == Some(&anchored.cursor.id);
                let elapsed = now.saturating_duration_since(anchored.since);
                let opacity = if hovered {
                    1.
                } else {
                    remote_cursors::label_opacity(elapsed)
                };
                let (label, width) =
                    remote_cursors::shape_label(&anchored.cursor.name, opacity, window, cx);
                let geometry = remote_cursors::caret_geometry(
                    caret.left(),
                    caret.top(),
                    frame.line_height,
                    width,
                    bounds.top(),
                );
                animating |= !hovered && opacity > 0.;
                remote_cursors::paint(
                    &geometry,
                    anchored.cursor.color,
                    &label,
                    opacity,
                    window,
                    cx,
                );
                painted.cursors.push(PaintedCursor {
                    id: anchored.cursor.id.clone(),
                    bar: geometry.bar,
                    label: geometry.label,
                    hover: geometry.hover,
                    label_opacity: opacity,
                    label_below: geometry.label_below,
                });
            }
            if animating {
                window.request_animation_frame();
            }
        });
        *self.painted.borrow_mut() = painted;
    }

    /// Where each inline text stands this frame.
    pub(super) fn inline_places(
        &self,
        frame: &Frame,
        text: &BufferSnapshot,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<InlinePlace> {
        let details = self
            .editor
            .update(cx, |editor, cx| editor.text_layout_details(window, cx));
        let display = &frame.display().display_snapshot;
        // Zed lays the inlays at one point out in splice order across every
        // layer, and inlay ids grow with each splice.
        let mut at_offset: HashMap<usize, Vec<(project::InlayId, usize)>> = HashMap::new();
        for anchored in self.inline.values().flatten() {
            at_offset
                .entry(anchored.anchor.to_offset(text))
                .or_default()
                .push((anchored.id, anchored.item.text.len()));
        }
        let mut places = Vec::new();
        for (layer, items) in &self.inline {
            for anchored in items {
                let offset = anchored.anchor.to_offset(text);
                let before: usize = at_offset[&offset]
                    .iter()
                    .filter(|(id, _)| *id < anchored.id)
                    .map(|(_, len)| len)
                    .sum();
                let Some(caret) =
                    geometry::caret_rect(&self.editor, text, offset, bounds, window, cx)
                else {
                    continue;
                };
                let (base, rows) = frame.inline_rows(
                    anchored.anchor.to_point(text),
                    before,
                    anchored.item.text.len(),
                );
                let origin = caret.left() - display.x_for_display_point(base, &details);
                let rows = rows
                    .into_iter()
                    .enumerate()
                    .map(|(index, (from, to))| InlineRow {
                        top: caret.top() + frame.line_height * (from.row().0 - base.row().0) as f32,
                        left: origin + display.x_for_display_point(from, &details),
                        right: origin + display.x_for_display_point(to, &details),
                        first: index == 0,
                        from,
                        to,
                    })
                    .collect();
                places.push(InlinePlace {
                    layer,
                    offset,
                    item: anchored.item.clone(),
                    rows,
                });
            }
        }
        places
    }

    fn update_hovered_cursor(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let hovered = self.painted.borrow().cursors.iter().find_map(|painted| {
            painted
                .hover
                .contains(&position)
                .then(|| painted.id.clone())
        });
        if hovered != self.hovered_cursor {
            self.hovered_cursor = hovered;
            cx.notify();
        }
    }
}
