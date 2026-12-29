//! The shape the reader's selection is painted as: one even outline over
//! prose and formulas, with room around the text, after the way textglide
//! (github.com/exezbcz/textglide) draws one; the code is Lattice's own.
//!
//! Find's hits and a note's highlight keep `PageText::highlight`'s tight box
//! per line: a note's boxes are saved and written into an exported PDF, where
//! padding would mark more than the words.
//!
//! One rule holds at every step: nothing that joins or pads the selected
//! glyphs may reach the middle of a glyph that is not selected, so the shape
//! shows what copying takes. The exception is a symbol set inside a selected
//! glyph's own box (an accent over its letter, what stands under a radical),
//! which cannot be left out.

use std::ops::Range;

pub use lattice_ui::selection_outline::Contour;
use lattice_ui::selection_outline::{LINE_GAP, PAD_X, PAD_Y, Rect, outline};

use super::text::{PageText, TextChar};

/// The widest space joined, in ems of the page's text, between parts of a row
/// that only partly share its height; parts level with each other are one row
/// however far apart, as an equation and its number are.
const ROW_GAP: f32 = 2.5;
/// A jump back up the page this deep starts another column.
const COLUMN_JUMP: f32 = 6.;

fn glyph_box(ch: &TextChar) -> Rect {
    Rect {
        x0: ch.x0,
        y0: ch.y0,
        x1: ch.x1,
        y1: ch.y1,
    }
}

/// The unselected glyphs near the selection.
struct Obstacles(Vec<Rect>);

impl Obstacles {
    fn clear(&self, rect: &Rect) -> bool {
        !self.0.iter().any(|glyph| rect.overlaps(&glyph.core()))
    }
}

/// A part of the shape and the column its text is in.
#[derive(Clone, Copy)]
struct Piece {
    rect: Rect,
    column: usize,
}

fn visible(ch: &TextChar) -> bool {
    ch.x1 > ch.x0 && ch.y1 > ch.y0 && !ch.ch.is_whitespace()
}

impl PageText {
    /// The outlines the selection of `range` is painted as on this page.
    pub fn selection_shape(&self, range: Range<usize>) -> Vec<Contour> {
        let em = self.em();
        outline(&self.selection_rects(range, em), em)
    }

    /// The size of the page's text: its glyph boxes are 1.05em tall
    /// (`engine/text_read.rs`), most of them body text.
    fn em(&self) -> f32 {
        let mut heights: Vec<f32> = self
            .chars
            .iter()
            .filter(|ch| visible(ch))
            .map(|ch| ch.y1 - ch.y0)
            .collect();
        heights.sort_by(f32::total_cmp);
        heights.get(heights.len() / 2).map_or(10., |h| h / 1.05)
    }

    /// The rectangles whose union is the selection's shape.
    fn selection_rects(&self, range: Range<usize>, em: f32) -> Vec<Rect> {
        let end = range.end.min(self.chars.len());
        let range = range.start.min(end)..end;
        let selected: Vec<Rect> = self.chars[range.clone()]
            .iter()
            .filter(|ch| visible(ch))
            .map(glyph_box)
            .collect();
        let Some(bounds) = selected.iter().copied().reduce(|a, b| a.union(&b)) else {
            return Vec::new();
        };
        let near = Rect {
            x0: bounds.x0 - 2. * em,
            y0: bounds.y0 - 2. * em,
            x1: bounds.x1 + 2. * em,
            y1: bounds.y1 + 2. * em,
        };
        let obstacles = Obstacles(
            self.chars
                .iter()
                .enumerate()
                .filter(|(ix, ch)| !range.contains(ix) && visible(ch))
                .map(|(_, ch)| glyph_box(ch))
                .filter(|glyph| {
                    let core = glyph.core();
                    near.overlaps(glyph)
                        && !selected.iter().any(|own| {
                            own.x0 <= core.x0
                                && own.x1 >= core.x1
                                && own.y0 <= core.y0
                                && own.y1 >= core.y1
                        })
                })
                .collect(),
        );
        let mut pieces = self.line_pieces(&range, em, &obstacles);
        join_rows(&mut pieces, em, &obstacles);
        pad(&mut pieces, em, &obstacles);
        align(&mut pieces, em, &obstacles);
        let mut rects: Vec<Rect> = pieces.iter().map(|piece| piece.rect).collect();
        rects.extend(bridges(&pieces, em, &obstacles));
        rects
    }

    /// Each line's selected glyphs, joined along it as far as nothing
    /// unselected is in the way, as tall as the line where that is clear.
    fn line_pieces(&self, range: &Range<usize>, em: f32, obstacles: &Obstacles) -> Vec<Piece> {
        let mut pieces = Vec::new();
        let mut column = 0;
        let mut above: Option<f32> = None;
        for line in self.lines() {
            let Some(whole) = self.chars[line.clone()]
                .iter()
                .filter(|ch| visible(ch))
                .map(glyph_box)
                .reduce(|a, b| a.union(&b))
            else {
                continue;
            };
            if above.is_some_and(|top| whole.y0 < top - COLUMN_JUMP * em) {
                column += 1;
            }
            above = Some(whole.y0);
            let start = line.start.max(range.start);
            let end = line.end.min(range.end);
            if start >= end {
                continue;
            }
            let mut glyphs: Vec<Rect> = self.chars[start..end]
                .iter()
                .filter(|ch| visible(ch))
                .map(glyph_box)
                .collect();
            glyphs.sort_by(|a, b| a.x0.total_cmp(&b.x0));
            let mut runs: Vec<Rect> = Vec::new();
            for glyph in glyphs {
                match runs.last_mut() {
                    Some(run) if obstacles.clear(&run.union(&glyph)) => {
                        *run = run.union(&glyph);
                    }
                    _ => runs.push(glyph),
                }
            }
            pieces.extend(runs.into_iter().map(|run| {
                let tall = Rect {
                    y0: whole.y0,
                    y1: whole.y1,
                    ..run
                };
                Piece {
                    rect: if obstacles.clear(&tall) { tall } else { run },
                    column,
                }
            }));
        }
        pieces
    }
}

/// Whether two pieces are parts of one row: beside each other at much the
/// same height (a script, a fraction's bar line), or a narrow part standing
/// within a wider one just over or under it (a limit, a numerator).
fn one_row(a: &Rect, b: &Rect, em: f32) -> bool {
    let shared = a.down(b) / a.height().min(b.height());
    let beside = shared >= 0.6 || (shared >= 0.25 && a.across(b) >= -ROW_GAP * em);
    let (narrow, wide) = if a.width() <= b.width() {
        (a, b)
    } else {
        (b, a)
    };
    // Within the wider one, not from its left edge: a paragraph's short last
    // line starts there and stays its own.
    let part = a.down(b) >= -0.35 * em
        && narrow.width() <= 6. * em
        && narrow.x0 > wide.x0 + 0.5 * em
        && narrow.x1 < wide.x1 - 0.5 * em;
    beside || part
}

fn join_rows(pieces: &mut Vec<Piece>, em: f32, obstacles: &Obstacles) {
    let mut a = 0;
    while a < pieces.len() {
        let joined = (a + 1..pieces.len()).find_map(|b| {
            let (first, second) = (pieces[a], pieces[b]);
            if first.column != second.column || !one_row(&first.rect, &second.rect, em) {
                return None;
            }
            let union = first.rect.union(&second.rect);
            obstacles.clear(&union).then_some((b, union))
        });
        match joined {
            // The grown piece is tried against all the others again.
            Some((b, union)) => {
                pieces[a].rect = union;
                pieces.remove(b);
                a = 0;
            }
            None => a += 1,
        }
    }
}

/// Room around each piece: the full padding, or most of the space to an
/// unselected glyph on that side, so neighbouring words, lines and columns
/// stay uncovered.
fn pad(pieces: &mut [Piece], em: f32, obstacles: &Obstacles) {
    for piece in pieces {
        let rect = piece.rect;
        let (mut left, mut right) = (PAD_X * em, PAD_X * em);
        let (mut top, mut bottom) = (PAD_Y * em, PAD_Y * em);
        for glyph in &obstacles.0 {
            // A box reaches a little past its letters above and below.
            let (y0, y1) = (
                glyph.y0 + 0.1 * glyph.height(),
                glyph.y1 - 0.1 * glyph.height(),
            );
            let (x, y) = ((glyph.x0 + glyph.x1) / 2., (glyph.y0 + glyph.y1) / 2.);
            if rect.down(glyph) > 0.25 * glyph.height() {
                if x < rect.x0 {
                    left = left.min(0.75 * (rect.x0 - glyph.x1).max(0.));
                } else if x > rect.x1 {
                    right = right.min(0.75 * (glyph.x0 - rect.x1).max(0.));
                }
            }
            if rect.across(glyph) > 0. {
                if y < rect.y0 {
                    top = top.min(0.75 * (rect.y0 - y1).max(0.));
                } else if y > rect.y1 {
                    bottom = bottom.min(0.75 * (y0 - rect.y1).max(0.));
                }
            }
        }
        let padded = Rect {
            x0: rect.x0 - left,
            y0: rect.y0 - top,
            x1: rect.x1 + right,
            y1: rect.y1 + bottom,
        };
        // A glyph off a corner is beside no side.
        if obstacles.clear(&padded) {
            piece.rect = padded;
        }
    }
}

/// Even out sides that differ by a little, so justified lines and stacked
/// parts share one edge instead of stepping.
fn align(pieces: &mut [Piece], em: f32, obstacles: &Obstacles) {
    let near = 0.4 * em;
    for a in 0..pieces.len() {
        for b in 0..pieces.len() {
            if a == b || pieces[a].column != pieces[b].column {
                continue;
            }
            let (rect, other) = (pieces[a].rect, pieces[b].rect);
            // Only rows that touch or nearly do.
            if rect.down(&other) < -LINE_GAP * em {
                continue;
            }
            let mut wider = rect;
            if other.x0 < rect.x0 && rect.x0 - other.x0 <= near {
                wider.x0 = other.x0;
            }
            if other.x1 > rect.x1 && other.x1 - rect.x1 <= near {
                wider.x1 = other.x1;
            }
            if wider != rect && obstacles.clear(&wider) {
                pieces[a].rect = wider;
            }
        }
    }
}

/// What closes the space under each piece down to the next row of its
/// column, where the two stand over one another.
fn bridges(pieces: &[Piece], em: f32, obstacles: &Obstacles) -> Vec<Rect> {
    let mut bridges = Vec::new();
    for upper in pieces {
        let under = |piece: &&Piece| {
            piece.column == upper.column
                && piece.rect.across(&upper.rect) > 0.
                && piece.rect.y1 > upper.rect.y1 + 0.5 * em
        };
        // The next row only: a bridge past a short line would cover it.
        let Some(next) = pieces
            .iter()
            .filter(under)
            .map(|piece| piece.rect.y0)
            .min_by(f32::total_cmp)
        else {
            continue;
        };
        for lower in pieces.iter().filter(under) {
            let gap = lower.rect.y0 - upper.rect.y1;
            if lower.rect.y0 > next + 0.3 * em || gap <= 0. || gap > LINE_GAP * em {
                continue;
            }
            let bridge = Rect {
                x0: upper.rect.x0.max(lower.rect.x0),
                y0: upper.rect.y1,
                x1: upper.rect.x1.min(lower.rect.x1),
                y1: lower.rect.y0,
            };
            // Across a wide space only a wide bridge reads as one shape.
            if gap > 0.65 * em && bridge.width() < (3. * em).max(2.2 * gap) {
                continue;
            }
            if obstacles.clear(&bridge) {
                bridges.push(bridge);
            }
        }
    }
    bridges
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Equation (8) of arXiv 2006.11239 and the line of prose under it, as
    /// `engine/text_read.rs` reads page 3 with the pinned PDFium: each
    /// character's box and code point, in reading order.
    const EQUATION_8: &str = "
206.2 574.1 213.0 584.0 4c
213.0 577.8 216.0 584.8 74
216.0 577.6 222.2 584.8 2212
222.2 577.8 226.2 584.8 31
229.5 574.1 237.2 584.0 3d
240.0 574.7 246.6 581.6 45
246.6 577.8 250.3 584.8 71
251.0 567.1 256.3 591.0 14
262.8 567.3 267.7 577.3 31
257.5 580.9 262.5 590.9 32
262.5 580.9 268.2 590.9 3c3
268.5 579.7 272.5 586.7 32
268.2 585.6 271.2 592.6 74
274.2 573.8 279.2 584.0 6b
279.2 574.6 286.2 583.6 b5
280.2 573.9 285.2 583.9 2dc
286.2 578.8 289.2 585.7 74
289.7 574.1 293.6 584.0 28
293.6 574.1 299.6 584.0 78
299.7 577.8 302.7 584.8 74
303.2 574.1 305.9 584.0 2c
307.6 574.1 313.6 584.0 78
313.6 577.8 317.6 584.8 30
318.1 574.1 322.0 584.0 29
324.2 573.8 331.9 584.0 2212
334.2 574.6 341.2 583.6 b5
341.2 578.8 345.0 585.7 3b8
345.7 574.1 349.6 584.0 28
349.6 574.1 355.6 584.0 78
355.6 577.8 358.6 584.8 74
359.1 574.1 361.9 584.0 2c
363.6 574.1 367.2 584.0 74
367.2 574.1 371.0 584.0 29
371.0 573.8 376.0 584.0 6b
376.0 572.2 380.0 579.2 32
380.5 567.1 385.7 591.0 15
388.0 574.1 395.7 584.0 2b
397.9 574.1 405.5 584.0 43
492.4 574.8 495.7 583.7 28
495.7 574.8 500.7 583.7 38
500.7 574.8 504.0 583.7 29
107.6 596.9 114.7 605.8 77
114.7 596.9 119.6 605.8 68
119.6 596.9 123.9 605.8 65
123.9 596.9 127.2 605.8 72
127.2 596.9 131.5 605.8 65
134.0 596.2 141.5 606.2 43
144.3 596.9 147.0 605.8 69
147.0 596.9 150.8 605.8 73
153.3 596.9 157.6 605.8 61
160.1 596.9 164.4 605.8 63
164.4 596.9 169.3 605.8 6f
169.3 596.9 174.2 605.8 6e
174.2 596.9 178.0 605.8 73
178.0 596.9 180.7 605.8 74
180.7 596.9 185.1 605.8 61
185.1 596.9 189.9 605.8 6e
189.9 596.9 192.7 605.8 74
195.1 596.9 197.9 605.8 74
197.8 596.9 202.7 605.8 68
202.7 596.9 207.1 605.8 61
207.1 596.9 209.8 605.8 74
212.3 596.9 217.1 605.8 64
217.1 596.9 222.0 605.8 6f
222.0 596.9 226.4 605.8 65
226.4 596.9 230.2 605.8 73
232.6 596.9 237.5 605.8 6e
237.5 596.9 242.4 605.8 6f
242.4 596.9 245.1 605.8 74
247.6 596.9 252.5 605.8 64
252.5 596.9 256.8 605.8 65
256.8 596.9 261.7 605.8 70
261.7 596.9 266.0 605.8 65
266.0 596.9 270.9 605.8 6e
270.9 596.9 275.8 605.8 64
278.3 596.9 283.2 605.8 6f
283.2 596.9 288.0 605.8 6e
290.5 596.2 295.2 606.2 3b8
295.5 596.9 297.9 605.8 2e
";

    fn equation_8() -> PageText {
        let chars = EQUATION_8
            .split('\n')
            .filter(|row| !row.is_empty())
            .map(|row| {
                let mut fields = row.split(' ');
                let mut side = || fields.next().unwrap().parse::<f32>().unwrap();
                let (x0, y0, x1, y1) = (side(), side(), side(), side());
                let code = u32::from_str_radix(fields.next().unwrap(), 16).unwrap();
                TextChar {
                    ch: char::from_u32(code).unwrap(),
                    x0,
                    y0,
                    x1,
                    y1,
                    size: 10.,
                    base: y1,
                    generated: false,
                }
            })
            .collect();
        PageText {
            chars,
            links: Vec::new(),
        }
    }

    /// Whether the outlines, filled by the even-odd rule, hold the point.
    fn painted(shape: &[Contour], x: f32, y: f32) -> bool {
        let mut inside = false;
        for contour in shape {
            let points: Vec<[f32; 2]> = contour
                .iter()
                .flat_map(|c| {
                    // The curve's two ends and its middle.
                    let middle = [0, 1].map(|i| (c.before[i] + 2. * c.at[i] + c.after[i]) / 4.);
                    [c.before, middle, c.after]
                })
                .collect();
            for (ix, a) in points.iter().enumerate() {
                let b = points[(ix + 1) % points.len()];
                if (a[1] > y) != (b[1] > y) && x < a[0] + (y - a[1]) / (b[1] - a[1]) * (b[0] - a[0])
                {
                    inside = !inside;
                }
            }
        }
        inside
    }

    fn middle(ch: &TextChar) -> (f32, f32) {
        ((ch.x0 + ch.x1) / 2., (ch.y0 + ch.y1) / 2.)
    }

    // The ask: a selection over prose and a formula shows as one shape, its
    // fraction, brackets and equation number in the formula's row.
    #[test]
    fn a_formula_and_the_prose_under_it_are_one_outline() {
        let text = equation_8();
        assert_eq!(text.selection_shape(0..text.chars.len()).len(), 1);
    }

    // The ask: part of a formula can be selected, and the highlight shows
    // what copying takes. Every range of the fixture: the middle of each
    // selected glyph is painted, and of no other, unless a selected glyph's
    // own box holds it.
    #[test]
    fn every_selection_paints_its_glyphs_and_no_others() {
        let text = equation_8();
        let count = text.chars.len();
        for start in 0..count {
            for end in start + 1..=count {
                let shape = text.selection_shape(start..end);
                let selected = &text.chars[start..end];
                for (ix, ch) in text.chars.iter().enumerate() {
                    if !visible(ch) {
                        continue;
                    }
                    let (x, y) = middle(ch);
                    if (start..end).contains(&ix) {
                        assert!(painted(&shape, x, y), "{start}..{end} leaves out {ix}");
                    } else if !selected
                        .iter()
                        .any(|own| own.x0 <= x && own.x1 >= x && own.y0 <= y && own.y1 >= y)
                    {
                        assert!(!painted(&shape, x, y), "{start}..{end} paints {ix}");
                    }
                }
            }
        }
    }

    // The ask: space between the text and the edge of its highlight.
    #[test]
    fn the_highlight_stands_off_its_text() {
        let text = equation_8();
        // The prose line: from the "w" of "where" on.
        let start = text.chars.iter().position(|ch| ch.ch == 'w').unwrap();
        let first = text.chars[start];
        let shape = text.selection_shape(start..text.chars.len());
        let (x, y) = middle(&first);
        assert!(painted(&shape, first.x0 - 1.5, y));
        assert!(painted(&shape, x, first.y1 + 1.2));
    }
}
