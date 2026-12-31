//! EPS figures whose name does not resolve from the folder TeX runs in.
//!
//! TeX finds `figs/plot.eps` through its search path (`search_paths`, or the
//! figure preview's `TEXINPUTS`), but the converter it then runs is handed the
//! name as written and searches nothing. Restricted shell escape cannot be
//! given a name that works: `repstopdf` writes nowhere above its folder
//! (`openout_any=p`). So the conversion TeX logged is run again here, from a
//! folder the output may be written in, still restricted, and TeX then finds
//! the PDF through the same search path.

use super::aux_files::{self, AuxFiles};
use super::build::{run_tracked, ActiveBuild};
use super::BuildSteps;
use crate::commands;
use crate::latex::BuildResult;
use crate::project::{creation_path, stays_inside};
use regex::Regex;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::OnceLock;

/// TeX stopping at its first error asks for one figure a run; the bound also
/// ends a loop over a source dated in the future, which no output catches up
/// with.
pub(super) const PASSES: usize = 32;

pub(super) enum Step {
    /// At least one PDF was written: TeX has to run again.
    Converted,
    Nothing,
    Stopped,
}

/// [`convert`] for a finished run of a document below the project folder.
/// Read from the log on success too: a figure changed since its PDF was made
/// would otherwise stay as it was.
pub(super) fn for_build(
    root: &Path, result: &BuildResult, active: &ActiveBuild, steps: &BuildSteps, layout: AuxFiles,
) -> Step {
    let folder = Path::new(&result.root_document).parent();
    let halted = result
        .diagnostics
        .iter()
        .any(|diagnostic| matches!(diagnostic.code, Some("build-cancelled" | "build-stalled")));
    let Some(folder) = folder.filter(|folder| !folder.as_os_str().is_empty() && !halted) else {
        return Step::Nothing;
    };
    let log = aux_files::in_layout(root, &result.root_document, "log", layout);
    let log = fs::read(log).unwrap_or_default();
    let log = String::from_utf8_lossy(&log);
    convert(&log, &root.join(folder), &[root.to_path_buf()], None, |command| {
        run_tracked(command, active, steps, "Could not convert an EPS figure. ", "repstopdf: ")
    })
}

/// Run the conversions in `log` that failed for want of the source. TeX ran
/// in `tex_folder` and searched `search` after it. Each PDF goes under `into`,
/// or under the folder its source was found in. `run` answers the output and
/// whether the run was stopped.
pub(super) fn convert(
    log: &str, tex_folder: &Path, search: &[PathBuf], into: Option<&Path>,
    mut run: impl FnMut(Command) -> Result<(Output, bool), String>,
) -> Step {
    let mut step = Step::Nothing;
    for (program, output, source) in conversions(log) {
        // TeX's own converter can reach this one.
        if tex_folder.join(source).is_file() {
            continue;
        }
        let Some(found) = search.iter().find(|folder| folder.join(source).is_file()) else {
            continue;
        };
        let current = into
            .into_iter()
            .chain(search.iter().map(PathBuf::as_path))
            .any(|folder| up_to_date(&folder.join(output), &found.join(source)));
        if current {
            continue;
        }
        let destination = into.unwrap_or(found);
        // The converter starts Ghostscript by name from here.
        if super::project_programs::check(destination, "").is_err() {
            continue;
        }
        // Refuses a symbolic link, which could lead the write out of the folder.
        let Ok(written) = creation_path(destination, output) else { continue };
        let mut command = commands::command(program);
        if program == "epstopdf" {
            command.arg("--restricted");
        }
        command.current_dir(destination).env("openout_any", "p");
        command.arg(format!("--outfile={output}"));
        if found == destination {
            command.arg(source);
        } else {
            command.arg(found.join(source));
        }
        // A converter that will not start leaves TeX's own error to say so.
        match run(command) {
            Ok((_, true)) => return Step::Stopped,
            Ok((ran, false)) if ran.status.success() && written.is_file() => step = Step::Converted,
            Ok(_) | Err(_) => {}
        }
    }
    step
}

/// The `(program, output, source)` of each conversion the epstopdf package
/// logged. A document can print such a line itself, so only what restricted
/// TeX could have asked for is taken: an `.eps` to its `-converted-to.pdf`,
/// both named inside their folder.
fn conversions(log: &str) -> Vec<(&str, &str, &str)> {
    static COMMAND: OnceLock<Regex> = OnceLock::new();
    let command = COMMAND.get_or_init(|| {
        Regex::new(r"Command: <(r?epstopdf) --outfile=(.+?-eps-converted-to\.pdf) (.+?\.(?i:eps))>")
            .expect("a valid pattern")
    });
    let inside = |name: &str| !name.starts_with(['-', '.']) && stays_inside(Path::new(name));
    command
        .captures_iter(log)
        .filter_map(|found| {
            let program = found.get(1)?.as_str();
            let (output, source) = (unquoted(found.get(2)?), unquoted(found.get(3)?));
            (inside(output) && inside(source)).then_some((program, output, source))
        })
        .collect()
}

/// TeX quotes a name with a space in it.
fn unquoted(name: regex::Match<'_>) -> &str {
    let name = name.as_str();
    name.strip_prefix('"').and_then(|rest| rest.strip_suffix('"')).unwrap_or(name)
}

fn up_to_date(output: &Path, source: &Path) -> bool {
    let modified = |path: &Path| fs::metadata(path).and_then(|file| file.modified()).ok();
    modified(output).is_some_and(|written| modified(source).is_some_and(|from| written >= from))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As TeX Live 2026's pdfLaTeX logged it, then the same line a document
    /// could print to aim the converter outside its folder.
    #[test]
    fn only_a_conversion_that_stays_in_its_folder_is_taken_from_the_log() {
        let log = "(epstopdf)             Command: <repstopdf --outfile=figs/figure-eps-converted-to.pdf figs/figure.eps>\n\
                   Command: <repstopdf --outfile=../figure-eps-converted-to.pdf figs/figure.eps>\n\
                   Command: <repstopdf --outfile=figs/figure-eps-converted-to.pdf /tmp/figure.eps>\n";
        assert_eq!(
            conversions(log),
            [("repstopdf", "figs/figure-eps-converted-to.pdf", "figs/figure.eps")]
        );
    }

    #[cfg(windows)]
    #[test]
    fn no_converter_starts_beside_a_program_named_like_a_tool() {
        let project = crate::test_support::TempDir::new("eps-stand-in");
        project.write("figs/figure.eps", "%!PS-Adobe-3.0 EPSF-3.0\n");
        let log =
            "Command: <repstopdf --outfile=figs/figure-eps-converted-to.pdf figs/figure.eps>\n";
        let started = || {
            let mut started = 0;
            let search = [project.to_path_buf()];
            convert(log, &project.join("paper"), &search, None, |_| {
                started += 1;
                Err(String::new())
            });
            started
        };
        assert_eq!(started(), 1);
        project.write("gs.exe", "");
        assert_eq!(started(), 0);
    }
}
