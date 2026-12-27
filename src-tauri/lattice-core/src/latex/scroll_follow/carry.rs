//! Line numbers carried between the text a PDF was compiled from and the text
//! as it has been edited since.

use std::ops::Range;

use diffy::{DiffOptions, Line};

/// A run of lines both texts have, from line `now` of the edited text and
/// line `then` of the compiled one (0-based).
#[derive(Clone, Copy, Debug)]
struct Run {
    now: usize,
    then: usize,
    len: usize,
}

#[derive(Debug)]
pub struct Carry {
    runs: Vec<Run>,
}

/// One edit a buffer made since the compile: the (row, column) stretch of the
/// compiled text it replaced, and the stretch of the edited text in its place.
pub type Edit = (Range<(u32, u32)>, Range<(u32, u32)>);

impl Carry {
    /// From the edits a buffer records, in order, between the `compiled` text
    /// and the `current` one. They say which of two equal lines was typed,
    /// which no comparison of the two texts can.
    pub fn from_edits(
        edits: impl IntoIterator<Item = Edit>, compiled: &str, current: &str,
    ) -> Self {
        let then: Vec<&str> = compiled.split('\n').collect();
        let now: Vec<&str> = current.split('\n').collect();
        // The stretches of lines the edits reach, one where two reach one line.
        let mut stretches: Vec<(Range<usize>, Range<usize>)> = Vec::new();
        for (old, new) in edits {
            // Whole lines in and out leave the line they end at alone; an edit
            // within a line reaches that line.
            let whole =
                [old.start, old.end, new.start, new.end].iter().all(|(_, column)| *column == 0);
            let past = usize::from(!whole);
            let old = old.start.0 as usize..(old.end.0 as usize + past).min(then.len());
            let new = new.start.0 as usize..(new.end.0 as usize + past).min(now.len());
            match stretches.last_mut() {
                Some((held_old, held_new))
                    if old.start < held_old.end || new.start < held_new.end =>
                {
                    held_old.end = held_old.end.max(old.end);
                    held_new.end = held_new.end.max(new.end);
                }
                _ => stretches.push((old, new)),
            }
        }
        let mut runs = Vec::new();
        let (mut at_then, mut at_now) = (0, 0);
        for (mut old, mut new) in stretches {
            // A line an edit reaches may be left as it was: lines pasted after
            // its end leave it at the head, lines cut there likewise.
            while !old.is_empty() && !new.is_empty() && then[old.start] == now[new.start] {
                (old.start, new.start) = (old.start + 1, new.start + 1);
            }
            while !old.is_empty() && !new.is_empty() && then[old.end - 1] == now[new.end - 1] {
                (old.end, new.end) = (old.end - 1, new.end - 1);
            }
            if old.start > at_then {
                runs.push(Run { now: at_now, then: at_then, len: old.start - at_then });
            }
            (at_then, at_now) = (old.end, new.end);
        }
        if then.len() > at_then {
            runs.push(Run { now: at_now, then: at_then, len: then.len() - at_then });
        }
        Self::ending(runs, then.len(), now.len())
    }

    /// From the two texts alone, for a file that was not open at the compile.
    pub fn new(compiled: &str, current: &str) -> Self {
        // The editor holds one line ending; the file on disk may hold another.
        let (compiled, current) = (compiled.replace("\r\n", "\n"), current.replace("\r\n", "\n"));
        let then_lines = compiled.split_inclusive('\n').count();
        let now_lines = current.split_inclusive('\n').count();
        if compiled == current {
            return Self::from_edits([], &compiled, &current);
        }
        // Context as long as both texts puts every line in the hunks, in order.
        let mut options = DiffOptions::new();
        options.set_context_len(then_lines + now_lines);
        let patch = options.create_patch(&compiled, &current);
        let mut runs: Vec<Run> = Vec::new();
        let (mut then, mut now) = (0, 0);
        for line in patch.hunks().iter().flat_map(|hunk| hunk.lines()) {
            match line {
                Line::Context(_) => {
                    match runs.last_mut() {
                        Some(run) if run.now + run.len == now && run.then + run.len == then => {
                            run.len += 1;
                        }
                        _ => runs.push(Run { now, then, len: 1 }),
                    }
                    (then, now) = (then + 1, now + 1);
                }
                Line::Delete(_) => then += 1,
                Line::Insert(_) => now += 1,
            }
        }
        Self::ending(runs, then_lines, now_lines)
    }

    /// The end of both texts answers the end of the other.
    fn ending(mut runs: Vec<Run>, then: usize, now: usize) -> Self {
        runs.push(Run { now, then, len: 0 });
        Self { runs }
    }

    /// Where line position `now` of the edited text (0-based, the fraction how
    /// far through the line) sits in the compiled text.
    pub fn to_compiled(&self, now: f64) -> f64 {
        self.carried(now, |run| (run.now, run.then))
    }

    /// The reverse of [`Self::to_compiled`].
    pub fn to_current(&self, then: f64) -> f64 {
        self.carried(then, |run| (run.then, run.now))
    }

    /// Lines in a run keep their place; an edited stretch between runs is
    /// spread evenly over what it replaced.
    fn carried(&self, at: f64, sides: impl Fn(&Run) -> (usize, usize)) -> f64 {
        let mut end = (0.0, 0.0);
        for run in &self.runs {
            let (from, to) = sides(run);
            let (from, to, len) = (from as f64, to as f64, run.len as f64);
            if at < from {
                return end.1 + (at - end.0).max(0.0) / (from - end.0) * (to - end.1);
            }
            if at < from + len {
                return to + (at - from);
            }
            end = (from + len, to + len);
        }
        end.1
    }
}
