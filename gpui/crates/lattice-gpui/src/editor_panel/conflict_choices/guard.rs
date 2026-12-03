//! The guards on a painted spot's marker text (`conflict_choices.rs`):
//! the stretches an edit made in the editor may not take part of unseen.

use std::ops::Range;

use language::{Bias, Point};

use super::Spot;

/// A stretch of marker text, with the line breaks that hold it on lines of
/// its own, and what it read when painted.
pub(super) struct Guard {
    pub(super) range: Range<language::Anchor>,
    pub(super) text: String,
}

/// The stretches each spot's guards cover: each run of marker rows (the
/// base's lines too while it is folded away) with the line break before it
/// and the one after it, so neither joining a line onto a marker nor typing
/// on a header row goes unseen. A run that starts the file, or follows the
/// previous spot's end marker, starts at its own row; typing at an edge
/// that is a line of text stays outside.
pub(super) fn guard_ranges(
    spots: &[Spot],
    expanded: &[bool],
    line_len: impl Fn(u32) -> u32,
    last_row: u32,
) -> Vec<Vec<(Range<Point>, Bias, Bias)>> {
    let mut guarded: Vec<Vec<u32>> = Vec::new();
    for (spot, &expanded) in spots.iter().zip(expanded) {
        let mut rows = vec![spot.start];
        if let Some(base) = spot.base {
            if expanded {
                rows.push(base);
            } else {
                rows.extend(base..spot.middle);
            }
        }
        rows.extend([spot.middle, spot.end]);
        guarded.push(rows);
    }
    let is_guarded = |row: u32| guarded.iter().flatten().any(|&guarded| guarded == row);
    guarded
        .iter()
        .map(|rows| {
            let mut runs: Vec<(u32, u32)> = Vec::new();
            for &row in rows {
                match runs.last_mut() {
                    Some((_, last)) if *last + 1 == row => *last = row,
                    _ => runs.push((row, row)),
                }
            }
            runs.into_iter()
                .map(|(first, last)| {
                    let (start, start_bias) = if first == 0 || is_guarded(first - 1) {
                        (Point::new(first, 0), Bias::Left)
                    } else {
                        (Point::new(first - 1, line_len(first - 1)), Bias::Right)
                    };
                    let (end, end_bias) = if last < last_row {
                        (Point::new(last + 1, 0), Bias::Left)
                    } else {
                        (Point::new(last, line_len(last)), Bias::Right)
                    };
                    (start..end, start_bias, end_bias)
                })
                .collect()
        })
        .collect()
}

/// Each line the guards hold, with how often `text` holds it as a line.
pub(super) fn guarded_lines(guards: &[Vec<Guard>], text: &str) -> Vec<(String, usize)> {
    let mut lines: Vec<String> = guards
        .iter()
        .flatten()
        .flat_map(|guard| guard.text.split('\n'))
        .filter(|line| !line.is_empty())
        .map(String::from)
        .collect();
    lines.sort();
    lines.dedup();
    lines
        .into_iter()
        .map(|line| {
            let count = text.split('\n').filter(|other| *other == line).count();
            (line, count)
        })
        .collect()
}

/// Whether `text` still holds every guarded line as often as it did.
pub(super) fn lines_intact(lines: &[(String, usize)], text: &str) -> bool {
    lines
        .iter()
        .all(|(line, count)| text.split('\n').filter(|other| other == line).count() >= *count)
}

/// Which of a spot's guards to put back: those an edit changed, unless it
/// changed every one, which is the whole spot taken on purpose.
pub(super) fn damaged_to_restore(recorded: &[&str], now: &[String]) -> Vec<usize> {
    let damaged: Vec<usize> = (0..recorded.len())
        .filter(|&index| now.get(index).map(String::as_str) != Some(recorded[index]))
        .collect();
    if damaged.len() == recorded.len() {
        Vec::new()
    } else {
        damaged
    }
}
