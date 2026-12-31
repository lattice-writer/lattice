use super::guard::{Limits, Ran, Stop};
use super::{ChangesExports, Failed, CANCELLED};
use std::path::Path;
use std::process::{Command, Output};

/// One export's children, run under its limits and stopped with it.
pub(super) struct Runner<'a> {
    /// The project's folder; a build runs in a copy of it, and reads an rc
    /// file only as the writer allowed it here.
    pub(super) project: &'a Path,
    pub(super) exports: &'a ChangesExports,
    pub(super) export: u64,
    pub(super) capture: &'a Path,
}

impl Runner<'_> {
    /// The child's output once it exits; a child that could not start is an
    /// `Attempt` with the OS error, one that was stopped ends the export.
    pub(super) fn output(
        &self, command: Command, limits: Limits, tool: &str,
    ) -> Result<Output, Failed> {
        match self.exports.run(self.export, command, limits, self.capture, tool) {
            Ok(Ran::Finished(output)) => Ok(output),
            Ok(Ran::Stopped(stop)) => Err(Failed::Export(stopped(tool, stop))),
            Err(error) => Err(Failed::Attempt(error.to_string())),
        }
    }
}

/// What the writer reads when `tool` was stopped, and what to try next.
fn stopped(tool: &str, stop: Stop) -> String {
    let gigabytes = |bytes: u64| format!("{:.1}", bytes as f64 / (1024.0 * 1024.0 * 1024.0));
    match (tool, stop) {
        (_, Stop::Cancelled) => CANCELLED.to_string(),
        ("latexdiff", Stop::TimedOut(time)) => format!("latexdiff was stopped after {} minutes without finishing. Compare two versions closer together, or move a very large generated file (a data table, a long listing) out of an \\input, then export again.", time.as_secs() / 60),
        ("latexdiff", Stop::OutOfMemory(bytes)) => format!("latexdiff was stopped when it used {} GB of memory. Compare two versions closer together, or move a very large generated file (a data table, a long listing) out of an \\input, then export again.", gigabytes(bytes)),
        (_, Stop::TimedOut(time)) => format!("The PDF with changes marked was stopped after {} minutes without finishing its build. Build the paper itself to check that it finishes, then export again.", time.as_secs() / 60),
        (_, Stop::OutOfMemory(bytes)) => format!("The PDF with changes marked was stopped when its build used {} GB of memory. Build the paper itself to check that it finishes, then export again.", gigabytes(bytes)),
    }
}
