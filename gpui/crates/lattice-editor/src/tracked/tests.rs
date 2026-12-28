use super::*;

const LINE: f32 = 24.;
const TYPE: f32 = 17.;

/// SplitMix64, so a failing case comes back from its seed alone.
struct Rng(u64);

impl Rng {
    fn below(&mut self, bound: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) % bound as u64) as usize
    }
}

/// The outline as a polygon, its curves cut into short straight steps.
fn polygon(steps: &[Step]) -> Vec<(f32, f32)> {
    let at = |p: Point<Pixels>| (f32::from(p.x), f32::from(p.y));
    let mut points: Vec<(f32, f32)> = Vec::new();
    for step in steps {
        match *step {
            Step::Move(to) | Step::Line(to) => points.push(at(to)),
            Step::Curve { to, control } => {
                let (from, c, to) = (*points.last().unwrap(), at(control), at(to));
                for cut in 1..=8 {
                    let t = cut as f32 / 8.;
                    let mix = |a: f32, b: f32, c: f32| {
                        (1. - t) * (1. - t) * a + 2. * t * (1. - t) * b + t * t * c
                    };
                    points.push((mix(from.0, c.0, to.0), mix(from.1, c.1, to.1)));
                }
            }
        }
    }
    points
}

fn inside(shapes: &[Vec<(f32, f32)>], x: f32, y: f32) -> bool {
    shapes.iter().any(|shape| {
        let mut odd = false;
        for (index, &(ax, ay)) in shape.iter().enumerate() {
            let (bx, by) = shape[(index + 1) % shape.len()];
            if (ay > y) != (by > y) && x < ax + (y - ay) / (by - ay) * (bx - ax) {
                odd = !odd;
            }
        }
        odd
    })
}

/// The ask: the tint and the strike cover the changed words. Whatever wraps
/// onto however many rows, the shape holds the middle of every glyph in the
/// range and reaches the middle of none outside it.
#[test]
fn a_block_covers_its_own_glyphs_and_no_others() {
    const SEED: u64 = 0x1a77_1ce0;
    let mut rng = Rng(SEED);
    for case in 0..3_000 {
        // Rows of glyph widths, from a narrow period to a wide Chinese
        // character, and a range that runs on from row to row.
        let rows: Vec<Vec<f32>> = (0..1 + rng.below(5))
            .map(|_| {
                (0..1 + rng.below(24))
                    .map(|_| 3. + rng.below(16) as f32)
                    .collect()
            })
            .collect();
        let first = rng.below(rows.len());
        let last = first + rng.below(rows.len() - first);
        let start = rng.below(rows[first].len());
        let end = if first == last {
            start + 1 + rng.below(rows[first].len() - start)
        } else {
            1 + rng.below(rows[last].len())
        };
        let selected = |row: usize, glyph: usize| {
            (first..=last).contains(&row)
                && (row != first || glyph >= start)
                && (row != last || glyph < end)
        };
        let x = |row: usize, glyph: usize| rows[row][..glyph].iter().sum::<f32>();
        let replaces = rng.below(3) == 0;
        let spans: Vec<Row> = (first..=last)
            .map(|row| {
                let from = if row == first { start } else { 0 };
                let to = if row == last { end } else { rows[row].len() };
                let beside = |glyph: Option<usize>| {
                    room(glyph.and_then(|g| rows[row].get(g)).map(|&w| px(w)))
                };
                Row {
                    top: px(row as f32 * LINE),
                    left: px(x(row, from)),
                    right: px(x(row, to)),
                    pad_left: if row != first {
                        PAD
                    } else if replaces {
                        -GAP_HALF
                    } else {
                        beside(from.checked_sub(1))
                    },
                    pad_right: if row != last { PAD } else { beside(Some(to)) },
                }
            })
            .collect();
        let factor = if rng.below(2) == 0 {
            HEIGHT
        } else {
            NOTE_HEIGHT
        };
        let shapes: Vec<_> = outlines(&spans, px(LINE), px(TYPE), factor)
            .iter()
            .map(|steps| polygon(steps))
            .collect();
        for (row, glyphs) in rows.iter().enumerate() {
            for (glyph, width) in glyphs.iter().enumerate() {
                let middle = x(row, glyph) + width / 2.;
                for share in [0.3, 0.5, 0.7] {
                    let y = row as f32 * LINE + (LINE - TYPE) / 2. + TYPE * share;
                    assert_eq!(
                        inside(&shapes, middle, y),
                        selected(row, glyph),
                        "seed {SEED:#x} case {case}: row {row} glyph {glyph} at {share}, \
                         {first}:{start}..{last}:{end} of {rows:?}"
                    );
                }
            }
        }
    }
}

fn row(left: f32, right: f32, top: f32) -> Row {
    Row {
        top: px(top),
        left: px(left),
        right: px(right),
        pad_left: PAD,
        pad_right: PAD,
    }
}

fn extent(shape: &[Step]) -> (f32, f32) {
    let (top, bottom) = polygon(shape)
        .iter()
        .fold((f32::MAX, f32::MIN), |(top, bottom), &(_, y)| {
            (top.min(y), bottom.max(y))
        });
    // The curves' arithmetic leaves a few millionths of a pixel.
    let hundredth = |value: f32| (value * 100.).round() / 100.;
    (hundredth(top), hundredth(bottom))
}

/// The ask (LATT-521): a saved note's mark leaves room around its text, 1.2
/// times the type's height.
#[test]
fn a_note_leaves_a_tenth_of_the_type_above_and_below() {
    // Type 20px tall centred on a 28px row from y = 100 runs from 104 to 124.
    let shapes = outlines(&[row(10., 50., 100.)], px(28.), px(20.), NOTE_HEIGHT);
    assert_eq!(extent(&shapes[0]), (102., 126.));
}

/// The ask: blocks on two lines never run into each other.
#[test]
fn a_block_stays_in_a_tight_row() {
    // Type as tall as its 20px row: the block stops half a pixel inside it.
    let shapes = outlines(&[row(0., 8., 100.)], px(20.), px(20.), HEIGHT);
    assert_eq!(extent(&shapes[0]), (100.5, 119.5));
}

/// The ask: the tint and the strike cover words, not the spaces at their ends.
#[test]
fn spaces_at_the_ends_are_left_bare() {
    assert_eq!(&" and then \n"[words(" and then \n")], "and then");
    // A change of nothing but space still shows.
    assert_eq!(words("  "), 0..2);
}
