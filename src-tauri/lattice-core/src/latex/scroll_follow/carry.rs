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
    /// From the edits a buffer records, in order. They say which of two equal
    /// lines was typed, which no comparison of the two texts can.
    pub fn from_edits(
        edits: impl IntoIterator<Item = Edit>, then_lines: usize, now_lines: usize,
    ) -> Self {
        let mut runs = Vec::new();
        let (mut then, mut now) = (0, 0);
        for (old, new) in edits {
            // Whole lines in and out leave the line they end at alone; an edit
            // within a line changes that line.
            let whole =
                [old.start, old.end, new.start, new.end].iter().all(|(_, column)| *column == 0);
            let past = usize::from(!whole);
            let start = old.start.0 as usize;
            if start > then {
                runs.push(Run { now, then, len: start - then });
            }
            then = then.max(old.end.0 as usize + past);
            now = now.max(new.end.0 as usize + past);
        }
        if then_lines > then {
            runs.push(Run { now, then, len: then_lines - then });
        }
        Self::ending(runs, then_lines, now_lines)
    }

    /// From the two texts alone, for a file that was not open at the compile.
    pub fn new(compiled: &str, current: &str) -> Self {
        // The editor holds one line ending; the file on disk may hold another.
        let (compiled, current) = (compiled.replace("\r\n", "\n"), current.replace("\r\n", "\n"));
        let then_lines = compiled.split_inclusive('\n').count();
        let now_lines = current.split_inclusive('\n').count();
        if compiled == current {
            return Self::from_edits([], then_lines, now_lines);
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
