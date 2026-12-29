//! The one shape a text selection is painted as, wherever the app draws text
//! itself: a tint over the union of the selection's boxes with room around the
//! text and rounded corners (the PDF reader's and the source editor's; the web
//! views' twin is `src/lib/selection-shape`). The unit is whatever the boxes are
//! in, PDF points or pixels, with `em` the text's size in the same unit.

use gpui::{Hsla, PathBuilder, Pixels, Point, Window};

/// All in ems of the text.
pub const PAD_X: f32 = 0.22;
pub const PAD_Y: f32 = 0.18;
/// Outer corners; inner ones, beside unselected words, take half.
pub const RADIUS: f32 = 0.3;
/// The height of a glyph's box, as the PDF's text is read.
pub const GLYPH: f32 = 1.05;
/// The deepest space closed between one row and the next below it.
pub const LINE_GAP: f32 = 1.65;

/// A rounded corner of an outline: the outline runs straight to `before`,
/// turns towards `at` and leaves at `after`, in the unit and from the origin
/// of the boxes it outlines.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Corner {
    pub before: [f32; 2],
    pub at: [f32; 2],
    pub after: [f32; 2],
}

/// One closed outline. Outlines never overlap; one inside another is a hole,
/// so they are filled by the even-odd rule.
pub type Contour = Vec<Corner>;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
}

impl Rect {
    pub fn width(&self) -> f32 {
        self.x1 - self.x0
    }

    pub fn height(&self) -> f32 {
        self.y1 - self.y0
    }

    pub fn union(&self, other: &Self) -> Self {
        Self {
            x0: self.x0.min(other.x0),
            y0: self.y0.min(other.y0),
            x1: self.x1.max(other.x1),
            y1: self.y1.max(other.y1),
        }
    }

    /// How much the two share across; negative is the gap between them.
    pub fn across(&self, other: &Self) -> f32 {
        self.x1.min(other.x1) - self.x0.max(other.x0)
    }

    /// The same, down the page.
    pub fn down(&self, other: &Self) -> f32 {
        self.y1.min(other.y1) - self.y0.max(other.y0)
    }

    pub fn overlaps(&self, other: &Self) -> bool {
        self.across(other) > 0. && self.down(other) > 0.
    }

    /// The middle of a glyph's box, which no highlight of others may touch.
    pub fn core(&self) -> Self {
        let (x, y) = (self.width() * 0.3, self.height() * 0.3);
        Self {
            x0: self.x0 + x,
            y0: self.y0 + y,
            x1: self.x1 - x,
            y1: self.y1 - y,
        }
    }
}

/// The union of `rects` as closed outlines with rounded corners.
pub fn outline(rects: &[Rect], em: f32) -> Vec<Contour> {
    // The plane cut at every side into cells, each in or out of the union.
    let cuts = |sides: fn(&Rect) -> [f32; 2]| {
        let mut cuts: Vec<f32> = rects.iter().flat_map(sides).collect();
        cuts.sort_by(f32::total_cmp);
        cuts.dedup_by(|a, b| (*a - *b).abs() < 0.01);
        cuts
    };
    let xs = cuts(|r| [r.x0, r.x1]);
    let ys = cuts(|r| [r.y0, r.y1]);
    if xs.len() < 2 || ys.len() < 2 {
        return Vec::new();
    }
    let (columns, rows) = (xs.len() - 1, ys.len() - 1);
    let mut filled = vec![false; columns * rows];
    let index = |cuts: &[f32], at: f32| cuts.partition_point(|cut| *cut < at - 0.01);
    for rect in rects {
        for row in index(&ys, rect.y0)..index(&ys, rect.y1).min(rows) {
            for column in index(&xs, rect.x0)..index(&xs, rect.x1).min(columns) {
                filled[row * columns + column] = true;
            }
        }
    }
    let inside = |column: isize, row: isize| {
        column >= 0
            && row >= 0
            && (column as usize) < columns
            && (row as usize) < rows
            && filled[row as usize * columns + column as usize]
    };
    // The cell sides where in meets out, each directed with the inside on its
    // right on screen.
    let mut edges = std::collections::BTreeMap::<(usize, usize), Vec<(usize, usize)>>::new();
    for row in 0..rows {
        for column in 0..columns {
            let (c, r) = (column as isize, row as isize);
            if !inside(c, r) {
                continue;
            }
            let mut edge = |from, to| edges.entry(from).or_default().push(to);
            if !inside(c, r - 1) {
                edge((column, row), (column + 1, row));
            }
            if !inside(c + 1, r) {
                edge((column + 1, row), (column + 1, row + 1));
            }
            if !inside(c, r + 1) {
                edge((column + 1, row + 1), (column, row + 1));
            }
            if !inside(c - 1, r) {
                edge((column, row + 1), (column, row));
            }
        }
    }
    let direction = |from: (usize, usize), to: (usize, usize)| {
        (
            (to.0 as isize - from.0 as isize).signum(),
            (to.1 as isize - from.1 as isize).signum(),
        )
    };
    let mut contours = Vec::new();
    while let Some(start) = edges.keys().next().copied() {
        let mut at = start;
        let mut heading = (0, 0);
        let mut turns: Vec<(usize, usize)> = Vec::new();
        while let Some(ways) = edges.get_mut(&at) {
            // Where two cells touch at a corner, turn right, round the one
            // being traced.
            let right = (-heading.1, heading.0);
            let pick = ways
                .iter()
                .position(|to| direction(at, *to) == right)
                .unwrap_or(0);
            let to = ways.swap_remove(pick);
            if ways.is_empty() {
                edges.remove(&at);
            }
            let next = direction(at, to);
            if next != heading {
                turns.push(at);
            }
            (at, heading) = (to, next);
            if at == start {
                break;
            }
        }
        let points: Vec<[f32; 2]> = turns.iter().map(|&(x, y)| [xs[x], ys[y]]).collect();
        contours.push(rounded(&points, em));
    }
    contours
}

/// A rectilinear outline's corners, rounded.
fn rounded(points: &[[f32; 2]], em: f32) -> Contour {
    let count = points.len();
    (0..count)
        .filter_map(|ix| {
            let at = points[ix];
            let previous = points[(ix + count - 1) % count];
            let next = points[(ix + 1) % count];
            let into = [at[0] - previous[0], at[1] - previous[1]];
            let out = [next[0] - at[0], next[1] - at[1]];
            let turn = into[0] * out[1] - into[1] * out[0];
            // The outline's first point can lie midway along a side.
            if turn == 0. {
                return None;
            }
            let (long_in, long_out) = (into[0].hypot(into[1]), out[0].hypot(out[1]));
            let radius = if turn > 0. { RADIUS } else { RADIUS / 2. } * em;
            let radius = radius.min(long_in / 2.).min(long_out / 2.);
            Some(Corner {
                before: [
                    at[0] - into[0] / long_in * radius,
                    at[1] - into[1] / long_in * radius,
                ],
                at,
                after: [
                    at[0] + out[0] / long_out * radius,
                    at[1] + out[1] / long_out * radius,
                ],
            })
        })
        .collect()
}

/// Fills `shape` as one path, so the tint is the same everywhere. `at` places a
/// point of the shape in the window.
pub fn paint(
    shape: &[Contour],
    at: impl Fn([f32; 2]) -> Point<Pixels>,
    color: Hsla,
    window: &mut Window,
) {
    let mut path = PathBuilder::fill();
    for contour in shape {
        let Some(first) = contour.first() else {
            continue;
        };
        path.move_to(at(first.before));
        for corner in contour {
            path.line_to(at(corner.before));
            path.curve_to(at(corner.after), at(corner.at));
        }
        path.close();
    }
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}
