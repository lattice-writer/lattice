//! The source editor's selection, painted as the PDF reader paints its own
//! (`lattice_ui::selection_outline`): a rounded block with room around the
//! text, rows that stack joined into one, never past the end of a line. Zed's
//! rectangles run into the margin after each line, so the theme leaves its
//! selection clear (`editor_theme`) and the adapter paints this one under the
//! editor, in the frame Zed lays it out.

use std::ops::Range;

use editor::{
    DisplayPoint,
    display_map::{DisplayRow, ToDisplayPoint as _},
};
use gpui::{Bounds, Context, Pixels, Window, point, px};
use language::{Bias, BufferSnapshot, Point};
use lattice_ui::{
    ActiveLattice as _, editor_theme,
    selection_outline::{self, Contour, GLYPH, PAD_X, PAD_Y, Rect},
};

use super::{LatticeEditor, gutter_column};
use crate::{
    decorations::BandShape,
    geometry::{self, Frame},
};

/// A selected empty line's piece, about a space wide, in ems.
const EMPTY_PIECE: f32 = 0.3;

/// One visual row of a selection, in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Row {
    top: f32,
    left: f32,
    right: f32,
    /// A glyph that is not selected touches the row's left or right end, so
    /// the block takes no room on that side.
    touches_before: bool,
    touches_after: bool,
}

/// The rectangles a selection's rows make, `em` the text's size: a glyph's
/// box about each row's middle with room around it, and what closes the space
/// to the row below where the two stand over one another.
fn rects(rows: &[Row], line_height: f32, em: f32) -> Vec<Rect> {
    let half = (GLYPH / 2. + PAD_Y) * em;
    let boxes: Vec<Rect> = rows
        .iter()
        .map(|row| {
            let middle = row.top + line_height / 2.;
            let pad = |touches| if touches { 0. } else { PAD_X * em };
            Rect {
                x0: row.left - pad(row.touches_before),
                y0: middle - half,
                x1: row.right + pad(row.touches_after),
                y1: middle + half,
            }
        })
        .collect();
    let mut bridges = Vec::new();
    for (pair, shapes) in rows.windows(2).zip(boxes.windows(2)) {
        let (upper, lower) = (shapes[0], shapes[1]);
        let next = (pair[1].top - pair[0].top - line_height).abs() < 0.5;
        let across = upper.across(&lower);
        if next && across > 0. && lower.y0 > upper.y1 {
            bridges.push(Rect {
                x0: upper.x0.max(lower.x0),
                y0: upper.y1,
                x1: upper.x1.min(lower.x1),
                y1: lower.y0,
            });
        }
    }
    boxes.into_iter().chain(bridges).collect()
}

impl LatticeEditor {
    /// The outlines of every selection on screen, with their colour: the
    /// editor's own, and a passage kept looking selected (a note's draft).
    pub(super) fn selection_shapes(
        &self,
        frame: &Frame,
        text: &BufferSnapshot,
        editor_bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<(Vec<Contour>, gpui::Hsla)> {
        let display = &frame.display().display_snapshot;
        let focused = self.editor.read(cx).is_focused(window);
        let (own, line_mode) = {
            let selections = &self.editor.read(cx).selections;
            let own: Vec<Range<Point>> = selections
                .all::<Point>(display)
                .into_iter()
                .map(|selection| selection.start..selection.end)
                .collect();
            (own, selections.line_mode())
        };
        let drafts: Vec<Range<Point>> = self
            .bands
            .values()
            .flatten()
            .filter(|band| band.shape == BandShape::Selection)
            .map(|band| {
                use language::ToPoint as _;
                band.range.start.to_point(text)..band.range.end.to_point(text)
            })
            .filter(|range| range.start < range.end)
            .collect();
        // A draft stands for the selection over the same words, at full
        // strength though the keyboard is in the note.
        let ranges = own
            .into_iter()
            .filter(|range| (line_mode || range.start < range.end) && !drafts.contains(range))
            .map(|range| (range, focused, line_mode))
            .chain(drafts.iter().map(|range| (range.clone(), true, false)));

        let first = frame.first_visible_row().0.saturating_sub(1);
        let last = (first + frame.visible_rows() as u32 + 1).min(display.max_point().row().0);
        let indent = |row: u32| match row {
            0 => 0,
            row => display.soft_wrap_indent(DisplayRow(row - 1)).unwrap_or(0),
        };
        let em = f32::from(gutter_column::buffer_font(cx).1);
        let line_height = f32::from(frame.line_height);
        let color = {
            let lattice = cx.lattice();
            editor_theme::selection(lattice.code_theme, &lattice.palette)
        };
        let details = self
            .editor
            .update(cx, |editor, cx| editor.text_layout_details(window, cx));
        let mut origin: Option<Pixels> = None;
        let mut shapes: [Vec<Rect>; 2] = Default::default();
        for (range, strong, lines) in ranges {
            let (mut start, mut end) = (
                range.start.to_display_point(display),
                range.end.to_display_point(display),
            );
            if lines {
                start = Point::new(range.start.row, 0).to_display_point(display);
                end = Point::new(range.end.row, text.line_len(range.end.row))
                    .to_display_point(display);
            }
            if end.row().0 < first || start.row().0 > last {
                continue;
            }
            // The rows cut off above and below the screen are no ends of the
            // selection.
            let opens = start.row().0 >= first;
            let closes = end.row().0 <= last;
            if !opens {
                start = DisplayPoint::new(DisplayRow(first), indent(first));
            }
            if !closes {
                end = DisplayPoint::new(DisplayRow(last), display.line_len(DisplayRow(last)));
            }
            let origin = match origin {
                Some(origin) => origin,
                None => {
                    let offset = start.to_offset(display, Bias::Left).0;
                    let Some(caret) =
                        geometry::caret_rect(&self.editor, text, offset, editor_bounds, window, cx)
                    else {
                        continue;
                    };
                    use language::ToPoint as _;
                    let at = offset.to_point(text).to_display_point(display);
                    *origin.insert(caret.left() - display.x_for_display_point(at, &details))
                }
            };
            let x = |row: DisplayRow, column: u32| {
                f32::from(
                    origin + display.x_for_display_point(DisplayPoint::new(row, column), &details),
                )
            };
            let pieces = frame.rows_between(start, end);
            let count = pieces.len();
            let mut rows = Vec::new();
            let mut stub = None;
            for (index, (from, to)) in pieces.into_iter().enumerate() {
                let row = from.row();
                let line = display.line(row);
                let opening = opens && index == 0;
                let closing = closes && index + 1 == count;
                let (left, mut right) = (from.column() as usize, to.column() as usize);
                let (left, right) = (left.min(line.len()), right.min(line.len()));
                // The spaces a line ends or wraps on stay bare.
                let right = if !closing && right == line.len() {
                    line[..right].trim_end().len().max(left)
                } else {
                    right
                };
                let top = f32::from(frame.display_row_top(row.0));
                let filled = right > left;
                let start_x = x(row, left as u32);
                let piece = Row {
                    top,
                    left: start_x,
                    right: if filled {
                        x(row, right as u32)
                    } else {
                        start_x + EMPTY_PIECE * em
                    },
                    touches_before: filled
                        && line[..left]
                            .chars()
                            .next_back()
                            .is_some_and(|c| !c.is_whitespace()),
                    touches_after: filled
                        && line[right..]
                            .chars()
                            .next()
                            .is_some_and(|c| !c.is_whitespace()),
                };
                // An empty piece stands for a selected blank line only: the
                // row the selection ends before, and the end of the line it
                // starts at, hold nothing of it.
                if !filled && (closing || (opening && !line.is_empty())) {
                    stub.get_or_insert(piece);
                    continue;
                }
                rows.push(piece);
            }
            // Line breaks alone.
            if rows.is_empty() {
                rows.extend(stub);
            }
            shapes[usize::from(strong)].extend(self::rects(&rows, line_height, em));
        }
        shapes
            .into_iter()
            .zip([color.opacity(0.5), color])
            .filter(|(rects, _)| !rects.is_empty())
            .map(|(rects, color)| (selection_outline::outline(&rects, em), color))
            .collect()
    }
}

/// Fills a selection's outlines, whose points are window pixels.
pub(super) fn paint(shape: &[Contour], color: gpui::Hsla, window: &mut Window) {
    selection_outline::paint(shape, |[x, y]| point(px(x), px(y)), color, window);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(line: u32, left: f32, right: f32) -> Row {
        Row {
            top: line as f32 * 20.,
            left,
            right,
            touches_before: false,
            touches_after: false,
        }
    }

    // The ask: the PDF's block, `.22em` to each side and `.18em` above and
    // below the text, rows joined, nothing past a line's end.
    #[test]
    fn stacked_rows_make_one_block_with_room_around_the_text() {
        let shapes = selection_outline::outline(
            &rects(&[row(0, 50., 120.), row(1, 10., 90.)], 20., 10.),
            10.,
        );
        assert_eq!(shapes.len(), 1);
        let xs = shapes[0].iter().map(|corner| corner.at[0]);
        let ys = shapes[0].iter().map(|corner| corner.at[1]);
        assert!((xs.clone().fold(f32::MAX, f32::min) - 7.8).abs() < 0.01);
        assert!((xs.fold(f32::MIN, f32::max) - 122.2).abs() < 0.01);
        // 1.05em of glyph and .18em each side, about the rows' middles 10 and 30.
        assert!((ys.clone().fold(f32::MAX, f32::min) - 2.95).abs() < 0.01);
        assert!((ys.fold(f32::MIN, f32::max) - 37.05).abs() < 0.01);
    }

    // The shape shows what copying takes: no room over a glyph left out.
    #[test]
    fn a_side_touching_unselected_text_takes_no_room() {
        let mut part = row(0, 30., 60.);
        part.touches_before = true;
        let found = rects(&[part], 20., 10.);
        assert_eq!(found[0].x0, 30.);
        assert!((found[0].x1 - 62.2).abs() < 0.01);
    }

    // Rows that do not stand over one another stay two blocks.
    #[test]
    fn rows_apart_are_not_joined() {
        let shapes = selection_outline::outline(
            &rects(&[row(0, 100., 130.), row(1, 10., 40.)], 20., 10.),
            10.,
        );
        assert_eq!(shapes.len(), 2);
    }
}
