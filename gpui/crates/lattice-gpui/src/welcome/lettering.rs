//! "Lattice" in pointed-pen lettering, written once on the welcome page.
//!
//! The strokes are the pen's own path (`lettering.json`: per point x, y, the
//! stroke's width there, and the time the pen reaches it, 0 to 1 over the
//! whole word, in a 868 × 324 frame). The clock is one eased curve over
//! [`WRITE_SECS`]: every frame the pen tip is wherever that curve has the
//! writing time, interpolated between two data points, so it moves smoothly
//! instead of jumping from point to point. Each stroke is painted as a
//! ribbon of quads, a disc at its ends, filled with the ocean gradient
//! (light: #0F4C81 to #167F96 to #2E9C82; dark: #7DB8F0 to #67CFD9 to
//! #7EDDB8) by x: GPUI's gradient fills only two stops and across one path's
//! own bounds, so the ribbon is painted in [`BANDS`] solid-colour bands,
//! which at 400 px wide step less than one colour level apart.
//!
//! The ribbon's quads all wind the same way, which is what lets one path's
//! overlaps (a stroke crossing itself, a disc over a quad) fill rather than
//! cancel under the non-zero rule.

use std::{sync::OnceLock, time::Instant};

use gpui::{
    Bounds, FillOptions, Hsla, IntoElement, PathBuilder, PathStyle, Pixels, Point, Styled as _,
    Window, canvas, point, px, rgb,
};
use lattice_ui::{Appearance, interaction::mix};
use serde::Deserialize;

/// How long the pen takes over the whole word.
pub const WRITE_SECS: f32 = 3.0;
/// How wide the word is drawn.
pub const WIDTH: f32 = 400.;
/// Solid-colour bands the gradient is painted in.
const BANDS: usize = 48;
/// Sides of the round end of a stroke.
const CAP_SIDES: usize = 10;

#[derive(Deserialize)]
struct Data {
    #[serde(rename = "viewBox")]
    view_box: [f32; 4],
    strokes: Vec<Vec<[f32; 4]>>,
}

fn data() -> &'static Data {
    static DATA: OnceLock<Data> = OnceLock::new();
    DATA.get_or_init(|| {
        serde_json::from_str(include_str!("lettering.json"))
            .expect("lettering.json holds the pen's strokes")
    })
}

/// The height the word takes at [`WIDTH`].
pub fn height() -> f32 {
    let [_, _, width, height] = data().view_box;
    WIDTH * height / width
}

/// The writing time (0 to 1) the pen has reached `elapsed` seconds in: an
/// ease-in-out that is half a cosine and half linear, so the pen starts and
/// ends gently and never crawls.
pub fn pen_time(elapsed: f32) -> f32 {
    let t = (elapsed / WRITE_SECS).clamp(0., 1.);
    0.5 * t + 0.5 * (0.5 - 0.5 * (std::f32::consts::PI * t).cos())
}

/// The ocean gradient at `at` (0 to 1) across the word.
pub fn ocean(appearance: Appearance, at: f32) -> Hsla {
    let stops: [u32; 3] = match appearance {
        Appearance::Light => [0x0F4C81, 0x167F96, 0x2E9C82],
        Appearance::Dark => [0x7DB8F0, 0x67CFD9, 0x7EDDB8],
    };
    let at = at.clamp(0., 1.) * 2.;
    let (from, to, t) = if at < 1. {
        (stops[0], stops[1], at)
    } else {
        (stops[1], stops[2], at - 1.)
    };
    mix(rgb(from).into(), rgb(to).into(), t)
}

/// A stroke's points the pen has reached by `time`, the last one
/// interpolated onto `time` itself.
fn reached(stroke: &[[f32; 4]], time: f32) -> Vec<[f32; 4]> {
    let mut out = Vec::new();
    for window in stroke.windows(2) {
        let (a, b) = (window[0], window[1]);
        if a[3] > time {
            return out;
        }
        out.push(a);
        if b[3] > time {
            let span = b[3] - a[3];
            let t = if span > 0. { (time - a[3]) / span } else { 0. };
            out.push([
                a[0] + (b[0] - a[0]) * t,
                a[1] + (b[1] - a[1]) * t,
                a[2] + (b[2] - a[2]) * t,
                time,
            ]);
            return out;
        }
    }
    if let Some(last) = stroke.last()
        && last[3] <= time
    {
        out.push(*last);
    }
    out
}

/// One filled shape of the ribbon: its corners in data units, wound the
/// same way as every other.
type Shape = Vec<(f32, f32)>;

/// The ribbon of one stroke's points as quads between neighbouring points
/// (offset by the width along the direction's normal, averaged at each
/// point so the strip has no gaps) and a disc at each end.
fn ribbon(points: &[[f32; 4]]) -> Vec<(Shape, f32)> {
    let mut shapes = Vec::new();
    if points.is_empty() {
        return shapes;
    }
    let normal = |ix: usize| -> (f32, f32) {
        let before = points[ix.saturating_sub(1)];
        let after = points[(ix + 1).min(points.len() - 1)];
        let (dx, dy) = (after[0] - before[0], after[1] - before[1]);
        let length = (dx * dx + dy * dy).sqrt();
        if length < 1e-4 {
            (0., 1.)
        } else {
            (-dy / length, dx / length)
        }
    };
    let edge = |ix: usize, side: f32| -> (f32, f32) {
        let (nx, ny) = normal(ix);
        let half = points[ix][2] / 2. * side;
        (points[ix][0] + nx * half, points[ix][1] + ny * half)
    };
    for ix in 0..points.len().saturating_sub(1) {
        let corners = vec![
            edge(ix, 1.),
            edge(ix + 1, 1.),
            edge(ix + 1, -1.),
            edge(ix, -1.),
        ];
        let middle = (points[ix][0] + points[ix + 1][0]) / 2.;
        shapes.push((corners, middle));
    }
    for end in [points[0], points[points.len() - 1]] {
        let radius = end[2] / 2.;
        // Against the quads' winding, which the angles here run opposite to.
        let disc = (0..CAP_SIDES)
            .map(|side| {
                let angle = -(side as f32) / CAP_SIDES as f32 * std::f32::consts::TAU;
                (end[0] + radius * angle.cos(), end[1] + radius * angle.sin())
            })
            .collect();
        shapes.push((disc, end[0]));
    }
    shapes
}

/// The word at writing time `time`, painted into `bounds`.
pub fn paint(bounds: Bounds<Pixels>, time: f32, appearance: Appearance, window: &mut Window) {
    let data = data();
    let [left, top, width, _] = data.view_box;
    let scale = WIDTH / width;
    let place = |(x, y): (f32, f32)| -> Point<Pixels> {
        bounds.origin + point(px((x - left) * scale), px((y - top) * scale))
    };
    let mut bands: Vec<Vec<Shape>> = vec![Vec::new(); BANDS];
    for stroke in &data.strokes {
        for (shape, at) in ribbon(&reached(stroke, time)) {
            let band = (((at - left) / width) * BANDS as f32).clamp(0., BANDS as f32 - 1.) as usize;
            bands[band].push(shape);
        }
    }
    for (ix, shapes) in bands.into_iter().enumerate() {
        if shapes.is_empty() {
            continue;
        }
        let mut path = PathBuilder::fill().with_style(PathStyle::Fill(FillOptions::non_zero()));
        for shape in shapes {
            for (corner_ix, corner) in shape.into_iter().enumerate() {
                if corner_ix == 0 {
                    path.move_to(place(corner));
                } else {
                    path.line_to(place(corner));
                }
            }
            path.close();
        }
        if let Ok(path) = path.build() {
            window.paint_path(path, ocean(appearance, (ix as f32 + 0.5) / BANDS as f32));
        }
    }
}

/// The word, written by `started` (a finished word when `None`); it asks for
/// frames while the pen is still going.
pub fn lettering(started: Option<Instant>, appearance: Appearance) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let elapsed = started.map_or(WRITE_SECS, |at| at.elapsed().as_secs_f32());
            paint(bounds, pen_time(elapsed), appearance, window);
            if elapsed < WRITE_SECS {
                window.request_animation_frame();
            }
        },
    )
    .w(px(WIDTH))
    .h(px(height()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pen_starts_at_zero_ends_at_one_and_never_goes_back() {
        assert_eq!(pen_time(0.), 0.);
        assert_eq!(pen_time(WRITE_SECS), 1.);
        assert_eq!(pen_time(WRITE_SECS * 2.), 1.);
        let mut last = 0.;
        for frame in 0..=180 {
            let time = pen_time(frame as f32 / 60.);
            assert!(time >= last, "frame {frame}");
            last = time;
        }
    }

    #[test]
    fn the_pen_tip_is_interpolated_between_data_points() {
        let stroke = [[0., 0., 4., 0.], [10., 0., 6., 1.]];
        let half = reached(&stroke, 0.5);
        assert_eq!(half.last().copied(), Some([5., 0., 5., 0.5]));
        assert_eq!(reached(&stroke, 1.).last().copied(), Some(stroke[1]));
        assert!(reached(&stroke, -0.1).is_empty());
    }

    #[test]
    fn the_lettering_is_five_strokes_ending_at_time_one() {
        let data = data();
        assert_eq!(data.strokes.len(), 5);
        let last = data
            .strokes
            .iter()
            .flat_map(|stroke| stroke.iter().map(|point| point[3]))
            .fold(0., f32::max);
        assert_eq!(last, 1.);
        assert!((height() - 149.4).abs() < 0.5);
    }

    #[test]
    fn every_shape_of_the_ribbon_winds_the_same_way() {
        let stroke = [[0., 0., 4., 0.], [10., 5., 4., 0.5], [0., 10., 4., 1.]];
        let area = |shape: &Shape| -> f32 {
            shape
                .iter()
                .zip(shape.iter().cycle().skip(1))
                .map(|(a, b)| a.0 * b.1 - b.0 * a.1)
                .sum::<f32>()
        };
        let signs: Vec<bool> = ribbon(&stroke)
            .iter()
            .map(|(shape, _)| area(shape) < 0.)
            .collect();
        assert!(signs.iter().all(|sign| *sign), "{signs:?}");
    }

    #[test]
    fn the_gradient_runs_from_the_first_stop_to_the_last() {
        assert_eq!(ocean(Appearance::Light, 0.), Hsla::from(rgb(0x0F4C81)));
        assert_eq!(ocean(Appearance::Light, 1.), Hsla::from(rgb(0x2E9C82)));
        assert_eq!(ocean(Appearance::Dark, 0.5), Hsla::from(rgb(0x67CFD9)));
    }
}
