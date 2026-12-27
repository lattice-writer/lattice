//! Line numbers carried between the text a PDF was compiled from and the text
//! as it has been edited since.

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

impl Carry {
    pub fn new(compiled: &str, current: &str) -> Self {
        let (then_lines, now_lines) =
            (compiled.split_inclusive('\n').count(), current.split_inclusive('\n').count());
        let ends = |runs: &mut Vec<Run>| {
            runs.push(Run { now: now_lines, then: then_lines, len: 0 });
        };
        if compiled == current {
            let mut runs = vec![Run { now: 0, then: 0, len: now_lines }];
            ends(&mut runs);
            return Self { runs };
        }
        // Context as long as both texts puts every line in the hunks, in order.
        let mut options = DiffOptions::new();
        options.set_context_len(then_lines + now_lines);
        let patch = options.create_patch(compiled, current);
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
        ends(&mut runs);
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
