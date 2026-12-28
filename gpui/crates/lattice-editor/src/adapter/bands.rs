//! Blocks under the text: a [`Band`], and the tint under words a tracked
//! change took out. Zed's background highlight washes the whole line box, so
//! the adapter paints these itself, under the editor and in the frame Zed
//! lays it out, as it paints the current line, in the shapes of
//! [`crate::tracked`].

use std::ops::Range;

use editor::{
    DisplayPoint, HighlightedRange, HighlightedRangeLine, display_map::ToDisplayPoint as _,
};
use gpui::{App, Bounds, Context, Hsla, Pixels, Window, point, px, size};
use language::{BufferSnapshot, ToOffset as _, ToPoint as _};

use super::LatticeEditor;
use crate::{
    decorations::{Band, BandShape},
    geometry::{self, Frame},
    inline_texts::{self, InlineLook},
    tracked,
};

/// A band anchored to its text, so it moves with edits made after it was
/// set.
pub(super) struct AnchoredBand {
    range: Range<language::Anchor>,
    tint: Hsla,
    shape: BandShape,
}

/// What is painted under the text this frame.
enum Under {
    Block(Vec<tracked::Step>, Hsla),
    Selection(HighlightedRange),
}

impl LatticeEditor {
    /// Replace `layer`'s bands.
    pub fn set_bands(&mut self, layer: &'static str, bands: Vec<Band>, cx: &mut Context<Self>) {
        let text = self.buffer.read(cx).snapshot();
        let anchored: Vec<AnchoredBand> = bands
            .into_iter()
            .filter(|band| band.range.start < band.range.end)
            .map(|band| AnchoredBand {
                range: text.anchor_before(band.range.start.min(text.len()))
                    ..text.anchor_after(band.range.end.min(text.len())),
                tint: band.tint,
                shape: band.shape,
            })
            .collect();
        let changed = if anchored.is_empty() {
            self.bands.remove(layer).is_some()
        } else {
            self.bands.insert(layer, anchored);
            true
        };
        if changed {
            cx.notify();
        }
    }

    /// The ranges `layer`'s bands cover now, in buffer offsets.
    pub fn band_ranges(&self, layer: &'static str, cx: &App) -> Vec<Range<usize>> {
        let text = self.buffer.read(cx).snapshot();
        let mut ranges: Vec<Range<usize>> = self
            .bands
            .get(layer)
            .into_iter()
            .flatten()
            .map(|band| band.range.start.to_offset(&text)..band.range.end.to_offset(&text))
            .collect();
        ranges.sort_by_key(|range| (range.start, range.end));
        ranges
    }

    pub(super) fn paint_bands(
        &mut self,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let removed = self
            .inline
            .values()
            .flatten()
            .any(|anchored| matches!(anchored.item.look, InlineLook::Removed { .. }));
        if self.bands.is_empty() && !removed {
            return;
        }
        let Some(editor_bounds) = self.editor_bounds(bounds) else {
            return;
        };
        let Some(frame) = Frame::read(&self.editor, editor_bounds, window, cx) else {
            return;
        };
        let text = self.buffer.read(cx).snapshot();
        let mut under = self.band_blocks(&frame, &text, editor_bounds, window, cx);
        if removed {
            under.extend(self.removed_blocks(&frame, &text, editor_bounds, window, cx));
        }
        // A block at a line's start reaches left of the text.
        let mask = Bounds {
            origin: point(editor_bounds.left() - tracked::PAD, editor_bounds.top()),
            size: size(
                editor_bounds.size.width + tracked::PAD,
                editor_bounds.size.height,
            ),
        };
        window.with_content_mask(Some(gpui::ContentMask { bounds: mask }), |window| {
            for shape in under {
                match shape {
                    Under::Block(steps, color) => paint_outline(&steps, color, window),
                    Under::Selection(range) => range.paint(true, mask, window),
                }
            }
        });
    }

    fn band_blocks(
        &self,
        frame: &Frame,
        text: &BufferSnapshot,
        editor_bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Under> {
        if self.bands.is_empty() {
            return Vec::new();
        }
        let details = self
            .editor
            .update(cx, |editor, cx| editor.text_layout_details(window, cx));
        let text_height = super::caret_card::text_height(window, cx);
        let style = self
            .editor
            .update(cx, |editor, cx| editor.style(cx).clone());
        let focused = self.editor.read(cx).is_focused(window);
        let selection = {
            use editor::ToOffset as _;
            let editor = self.editor.read(cx);
            let snapshot = editor.buffer().read(cx).snapshot(cx);
            let newest = editor.selections.newest_anchor();
            newest.start.to_offset(&snapshot).0..newest.end.to_offset(&snapshot).0
        };
        let display = &frame.display().display_snapshot;
        // The length of the inlays standing at an offset, which a block
        // starting there leaves before it.
        let inlaid = |offset: usize| -> usize {
            self.inline
                .values()
                .flatten()
                .filter(|anchored| anchored.anchor.to_offset(text) == offset)
                .map(|anchored| anchored.item.text.len())
                .sum()
        };
        let mut under = Vec::new();
        for band in self.bands.values().flatten() {
            let mut range = band.range.start.to_offset(text)..band.range.end.to_offset(text);
            if range.is_empty() {
                continue;
            }
            let color = match band.shape {
                BandShape::Change => {
                    let slice: String = text.text_for_range(range.clone()).collect();
                    let words = tracked::words(&slice);
                    range = range.start + words.start..range.start + words.end;
                    band.tint
                }
                BandShape::Note => band.tint,
                BandShape::Selection => {
                    let color = style.local_player.selection;
                    if selection != range {
                        color
                    } else if focused {
                        continue;
                    } else {
                        // Zed draws an unfocused selection at half its
                        // strength; this makes up the other half under it.
                        color.opacity(0.5 / (1. - 0.5 * color.a))
                    }
                }
            };
            let start = range.start.to_point(text);
            let end = range.end.to_point(text);
            // A display point's x is measured from its row's start: the
            // caret before the band's first character places that start on
            // screen.
            let Some(caret) =
                geometry::caret_rect(&self.editor, text, range.start, editor_bounds, window, cx)
            else {
                continue;
            };
            let base = start.to_display_point(display);
            let origin = caret.left() - display.x_for_display_point(base, &details);
            let x = |at: DisplayPoint| origin + display.x_for_display_point(at, &details);
            let from = match inlaid(range.start) {
                0 => base,
                len => frame
                    .inline_rows(start, 0, len)
                    .1
                    .last()
                    .map_or(base, |row| row.1),
            };
            let mut rows: Vec<_> = frame.rows_between(from, end.to_display_point(display));
            let filled = |row: &(DisplayPoint, DisplayPoint)| row.1.column() > row.0.column();
            match (rows.iter().position(filled), rows.iter().rposition(filled)) {
                (Some(first), Some(last)) => {
                    rows.truncate(last + 1);
                    rows.drain(..first);
                }
                // Line breaks alone.
                _ => rows.truncate(1),
            }
            if rows.is_empty() {
                continue;
            }
            let count = rows.len();
            let spans: Vec<(Pixels, Pixels, Pixels)> = rows
                .iter()
                .map(|row| {
                    let left = x(row.0);
                    let right = if filled(row) {
                        x(row.1)
                    } else {
                        left + tracked::STUB
                    };
                    (frame.display_row_top(row.0.row().0), left, right)
                })
                .collect();
            if band.shape == BandShape::Selection {
                let radius = frame.line_height * 0.15;
                under.push(Under::Selection(HighlightedRange {
                    start_y: spans[0].0,
                    line_height: frame.line_height,
                    corner_radius: radius,
                    color,
                    lines: spans
                        .iter()
                        .enumerate()
                        .map(|(index, &(_, left, right))| HighlightedRangeLine {
                            start_x: left,
                            end_x: if index + 1 == count {
                                right
                            } else {
                                right + radius
                            },
                        })
                        .collect(),
                }));
                continue;
            }
            let before = text
                .reversed_chars_at(range.start)
                .next()
                .filter(|c| *c != '\n');
            let after = text.chars_at(range.end).next().filter(|c| *c != '\n');
            // The old words of a replacement stand right before the new.
            let replaces = self.inline.values().flatten().any(|anchored| {
                matches!(anchored.item.look, InlineLook::Removed { .. })
                    && anchored.anchor.to_offset(text) == range.start
                    && !anchored.item.text.ends_with(char::is_whitespace)
            });
            let pad_left = if replaces && band.shape == BandShape::Change {
                -tracked::GAP_HALF
            } else {
                room_beside(before, &style.text, window, cx)
            };
            let pad_right = room_beside(after, &style.text, window, cx);
            let rows: Vec<tracked::Row> = spans
                .iter()
                .enumerate()
                .filter(|(_, span)| frame.shows_row(span.0))
                .map(|(index, &(top, left, right))| tracked::Row {
                    top,
                    left,
                    right,
                    pad_left: if index == 0 { pad_left } else { tracked::PAD },
                    pad_right: if index + 1 == count {
                        pad_right
                    } else {
                        tracked::PAD
                    },
                })
                .collect();
            let factor = if band.shape == BandShape::Note {
                tracked::NOTE_HEIGHT
            } else {
                tracked::HEIGHT
            };
            under.extend(
                tracked::outlines(&rows, frame.line_height, text_height, factor)
                    .into_iter()
                    .map(|steps| Under::Block(steps, color)),
            );
        }
        under
    }

    /// The tint under each removed text's words.
    fn removed_blocks(
        &self,
        frame: &Frame,
        text: &BufferSnapshot,
        editor_bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Under> {
        let text_height = super::caret_card::text_height(window, cx);
        let style = self
            .editor
            .update(cx, |editor, cx| editor.style(cx).text.clone());
        let places = self.inline_places(frame, text, editor_bounds, window, cx);
        let mut under = Vec::new();
        for place in places {
            let InlineLook::Removed { tint, .. } = place.item.look else {
                continue;
            };
            let removed = &place.item.text;
            let before = if removed.starts_with(char::is_whitespace) {
                None
            } else {
                text.reversed_chars_at(place.offset)
                    .next()
                    .filter(|c| *c != '\n')
            };
            let replaced = self.bands.values().flatten().any(|band| {
                band.shape == BandShape::Change
                    && band.range.start.to_offset(text) == place.offset
                    && !text
                        .chars_at(place.offset)
                        .next()
                        .is_some_and(char::is_whitespace)
            });
            let pad_left = room_beside(before, &style, window, cx);
            let pad_right = if removed.ends_with(char::is_whitespace) {
                tracked::PAD
            } else if replaced {
                -tracked::GAP_HALF
            } else {
                let after = text.chars_at(place.offset).next().filter(|c| *c != '\n');
                room_beside(after, &style, window, cx)
            };
            let rows = word_rows(
                &place.rows,
                removed,
                &style,
                pad_left,
                pad_right,
                window,
                cx,
            );
            let rows: Vec<tracked::Row> = rows
                .into_iter()
                .filter(|row| frame.shows_row(row.top))
                .collect();
            under.extend(
                tracked::outlines(&rows, frame.line_height, text_height, tracked::HEIGHT)
                    .into_iter()
                    .map(|steps| Under::Block(steps, tint)),
            );
        }
        under
    }
}

/// How far a block may reach over `neighbor`.
fn room_beside(
    neighbor: Option<char>,
    style: &gpui::TextStyle,
    window: &mut Window,
    cx: &App,
) -> Pixels {
    tracked::room(
        neighbor.map(|c| inline_texts::text_width(c.encode_utf8(&mut [0; 4]), style, window, cx)),
    )
}

/// An inline text's rows without the spaces at its ends, which a change's
/// block and strike leave bare.
pub(super) fn word_rows(
    rows: &[super::overlay::InlineRow],
    text: &str,
    style: &gpui::TextStyle,
    pad_left: Pixels,
    pad_right: Pixels,
    window: &mut Window,
    cx: &App,
) -> Vec<tracked::Row> {
    let words = tracked::words(text);
    let leading = inline_texts::text_width(&text[..words.start], style, window, cx);
    let trailing = inline_texts::text_width(&text[words.end..], style, window, cx);
    let count = rows.len();
    rows.iter()
        .enumerate()
        .map(|(index, row)| {
            let first = index == 0 && row.first;
            let last = index + 1 == count;
            tracked::Row {
                top: row.top,
                left: if first { row.left + leading } else { row.left },
                right: if last {
                    row.right - trailing
                } else {
                    row.right
                },
                pad_left: if first { pad_left } else { tracked::PAD },
                pad_right: if last { pad_right } else { tracked::PAD },
            }
        })
        .filter(|row| row.right > row.left + px(0.5))
        .collect()
}

fn paint_outline(steps: &[tracked::Step], color: Hsla, window: &mut Window) {
    let mut path = gpui::PathBuilder::fill();
    for step in steps {
        match *step {
            tracked::Step::Move(to) => path.move_to(to),
            tracked::Step::Line(to) => path.line_to(to),
            tracked::Step::Curve { to, control } => path.curve_to(to, control),
        }
    }
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}
