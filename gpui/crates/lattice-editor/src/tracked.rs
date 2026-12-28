//! How a tracked change looks, and the passage a note is written or saved on:
//! one rounded block around the words, painted under the text, with a strike
//! over removed words. [`changes`] is what a feature that tracks a change
//! calls; the adapter does the painting (`adapter/bands.rs`).

use std::ops::Range;

use gpui::{Hsla, Pixels, Point, point, px};
use lattice_ui::{Appearance, palette::Palette};

use crate::{
    decorations::{Band, BandShape},
    inline_texts::{InlineLook, InlineText},
};

pub const RADIUS: Pixels = px(4.);
/// A block over several rows is rounder, as its corners are fewer.
pub const RADIUS_JOINED: Pixels = px(5.);
/// How far a block reaches past its words on either side.
pub const PAD: Pixels = px(2.5);
/// A change's block, as a multiple of the type's height.
pub const HEIGHT: f32 = 1.16;
/// A saved note's: the 1.2 times the type a note's mark has always left.
pub const NOTE_HEIGHT: f32 = 1.2;
pub const STRIKE: Pixels = px(1.5);
/// The block left where only a line break was put in.
pub const STUB: Pixels = px(8.);
/// Each side of the 2px between a replacement's old and new words.
pub const GAP_HALF: Pixels = px(1.);

/// The colours of a change.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Colors {
    pub insert: Hsla,
    pub delete: Hsla,
    pub strike: Hsla,
}

/// The app's green for what was put in and its red for what was taken out,
/// twice as strong for the change the caret is on.
pub fn colors(palette: &Palette, current: bool) -> Colors {
    let dark = palette.appearance == Appearance::Dark;
    let strength = if current { 2. } else { 1. };
    let (insert, delete) = if dark { (0.20, 0.14) } else { (0.16, 0.11) };
    Colors {
        insert: palette.success.opacity(insert * strength),
        delete: palette.danger.opacity(delete * strength),
        strike: palette.danger.opacity(0.85),
    }
}

/// One change to the text as it is now.
#[derive(Clone, Debug)]
pub struct Change<'a> {
    /// What was put in; empty where words were only taken out.
    pub range: Range<usize>,
    /// What was taken out, shown struck through at `range.start`.
    pub removed: &'a str,
    /// The change the caret is on.
    pub current: bool,
}

/// The bands and inline texts that show `changes`, for
/// `LatticeEditor::set_bands` and `set_inline_texts`.
pub fn changes<'a>(
    changes: impl IntoIterator<Item = Change<'a>>,
    palette: &Palette,
) -> (Vec<Band>, Vec<InlineText>) {
    let mut bands = Vec::new();
    let mut inline = Vec::new();
    for change in changes {
        let colors = colors(palette, change.current);
        if !change.removed.is_empty() {
            inline.push(InlineText {
                offset: change.range.start,
                // One line, so the inlay and its measured width agree.
                text: change
                    .removed
                    .replace("\r\n", " ")
                    .replace(['\n', '\r'], " ")
                    .into(),
                look: InlineLook::Removed {
                    tint: colors.delete,
                    strike: colors.strike,
                    // The current one reads in the text's own colour: the
                    // secondary ink is too faint on the doubled red.
                    ink: change.current.then_some(palette.text),
                },
            });
        }
        if !change.range.is_empty() {
            bands.push(Band {
                range: change.range,
                tint: colors.insert,
                shape: BandShape::Change,
            });
        }
    }
    (bands, inline)
}

/// Where the words of `text` are, without the spaces and line breaks at its
/// ends; all of it when it is nothing else.
pub fn words(text: &str) -> Range<usize> {
    let start = text.len() - text.trim_start().len();
    let end = text.trim_end().len();
    if start < end {
        start..end
    } else {
        0..text.len()
    }
}

/// How far a block may reach over the character beside its words: never so
/// far as its middle, so it does not read as part of the change.
pub fn room(neighbor: Option<Pixels>) -> Pixels {
    neighbor.map_or(PAD, |width| PAD.min(width * 0.4))
}

/// A block's height on a row: `factor` times the type's, a pixel short of the
/// row at most, so the blocks of two lines never touch.
pub fn height(line_height: Pixels, text_height: Pixels, factor: f32) -> Pixels {
    (text_height * factor).min(line_height - px(1.))
}

/// The words of one display row under a block.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Row {
    /// The display row's top.
    pub top: Pixels,
    pub left: Pixels,
    pub right: Pixels,
    /// How far the block reaches past `left` and `right`; negative to stand
    /// clear of what is beside it.
    pub pad_left: Pixels,
    pub pad_right: Pixels,
}

/// One step of a block's outline, as `gpui::PathBuilder` takes it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    Move(Point<Pixels>),
    Line(Point<Pixels>),
    Curve {
        to: Point<Pixels>,
        control: Point<Pixels>,
    },
}

/// The outlines of the blocks over `rows`, top to bottom: rows that follow
/// each other and overlap make one block with stepped sides.
pub fn outlines(
    rows: &[Row],
    line_height: Pixels,
    text_height: Pixels,
    factor: f32,
) -> Vec<Vec<Step>> {
    let inset = (line_height - height(line_height, text_height, factor)) / 2.;
    let sides = |row: &Row| (row.left - row.pad_left, row.right + row.pad_right);
    let mut outlines = Vec::new();
    let mut start = 0;
    for end in 1..=rows.len() {
        let joined = rows.get(end).is_some_and(|next| {
            let above = &rows[end - 1];
            let (left, right) = sides(next);
            let (above_left, above_right) = sides(above);
            (next.top - above.top - line_height).abs() < px(0.5)
                && left < above_right
                && above_left < right
        });
        if joined {
            continue;
        }
        let block = &rows[start..end];
        start = end;
        let top = block[0].top + inset;
        let bottom = block[block.len() - 1].top + line_height - inset;
        let edges = |index: usize| {
            (
                if index == 0 { top } else { block[index].top },
                if index + 1 == block.len() {
                    bottom
                } else {
                    block[index + 1].top
                },
            )
        };
        let mut corners = Vec::with_capacity(block.len() * 4);
        for (index, row) in block.iter().enumerate() {
            let (_, right) = sides(row);
            let (above, below) = edges(index);
            corners.push(point(right, above));
            corners.push(point(right, below));
        }
        for (index, row) in block.iter().enumerate().rev() {
            let (left, _) = sides(row);
            let (above, below) = edges(index);
            corners.push(point(left, below));
            corners.push(point(left, above));
        }
        let radius = if block.len() > 1 {
            RADIUS_JOINED
        } else {
            RADIUS
        };
        outlines.push(rounded(straightened(corners), radius));
    }
    outlines
}

/// `corners` without repeats and without the points in the middle of a
/// straight side.
fn straightened(corners: Vec<Point<Pixels>>) -> Vec<Point<Pixels>> {
    let mut kept: Vec<Point<Pixels>> = Vec::with_capacity(corners.len());
    for corner in corners {
        if kept.last() != Some(&corner) {
            kept.push(corner);
        }
    }
    let count = kept.len();
    (0..count)
        .filter(|&at| {
            let (before, here, after) = (
                kept[(at + count - 1) % count],
                kept[at],
                kept[(at + 1) % count],
            );
            !((before.x == here.x && here.x == after.x)
                || (before.y == here.y && here.y == after.y))
        })
        .map(|at| kept[at])
        .collect()
}

/// The closed outline through `corners`, each rounded by `radius` or half its
/// shorter side.
fn rounded(corners: Vec<Point<Pixels>>, radius: Pixels) -> Vec<Step> {
    let count = corners.len();
    let toward = |from: Point<Pixels>, to: Point<Pixels>, by: Pixels| {
        let (dx, dy) = (f32::from(to.x - from.x), f32::from(to.y - from.y));
        let share = f32::from(by) / dx.hypot(dy);
        point(from.x + px(dx * share), from.y + px(dy * share))
    };
    let length =
        |a: Point<Pixels>, b: Point<Pixels>| px(f32::from(b.x - a.x).hypot(f32::from(b.y - a.y)));
    let mut steps = Vec::with_capacity(count * 2 + 2);
    for at in 0..count {
        let (before, here, after) = (
            corners[(at + count - 1) % count],
            corners[at],
            corners[(at + 1) % count],
        );
        let radius = radius
            .min(length(before, here) / 2.)
            .min(length(here, after) / 2.);
        let enter = toward(here, before, radius);
        steps.push(if at == 0 {
            Step::Move(enter)
        } else {
            Step::Line(enter)
        });
        steps.push(Step::Curve {
            to: toward(here, after, radius),
            control: here,
        });
    }
    if let Some(&Step::Move(first)) = steps.first() {
        steps.push(Step::Line(first));
    }
    steps
}

#[cfg(test)]
mod tests;
