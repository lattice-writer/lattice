//! Building the marked document with latexmk, as the paper is built.

use super::super::build_log::parse_diagnostics;
use super::super::engine_args::set_engine;
use super::super::{latexmk, project_programs, search_paths};
use super::guard::BUILD_LIMITS;
use super::{Failed, Runner};
use crate::commands;
use crate::models::{Diagnostic, ProjectManifest};
use std::fs;
use std::path::{Path, PathBuf};

/// The extension of the empty file a build that succeeded leaves beside its outputs.
pub(super) const FINISHED: &str = "finished";

/// Before a build of `marked`: unless the last one there succeeded, remove
/// the outputs it left (`main-changes.*`, but not the `.tex`), so this one
/// starts afresh. Review mode keeps its folder between builds, and TeX killed
/// while writing leaves an `.aux` cut mid-command, which stops every later
/// run at `\begin{document}` before it can be written again (#2162).
///
/// Success is what is recorded, and taken back here before TeX runs: nothing
/// is left to clean up when a build is killed, which also happens as Lattice
/// quits, and the build that replaced it may be writing here by then.
pub(super) fn discard_unfinished(newer: &Path, marked: &str) {
    let document = newer.join(marked);
    if fs::remove_file(document.with_extension(FINISHED)).is_ok() {
        return;
    }
    let (Some(folder), Some(stem)) = (document.parent(), document.file_stem()) else { return };
    let outputs = format!("{}.", stem.to_string_lossy());
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        if entry.file_name().to_string_lossy().starts_with(&outputs) && entry.path() != document {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// Build the marked document in the newer version's folder, as the paper is
/// built; the PDF's path, or the first error the log names (`None` when it
/// names none). `Err` only when latexmk could not start or was stopped.
pub(super) fn build_marked(
    run: &Runner, newer: &Path, marked: &str, manifest: &ProjectManifest,
) -> Result<Result<PathBuf, Option<Diagnostic>>, Failed> {
    discard_unfinished(newer, marked);
    project_programs::check(newer, marked).map_err(Failed::Export)?;
    let mut command = latexmk(newer);
    search_paths::search_project_folder(&mut command, marked);
    set_engine(&mut command, newer, manifest)
        .args(["-interaction=nonstopmode", "-file-line-error", "-halt-on-error"])
        .arg(marked);
    let output = run.output(command, BUILD_LIMITS, "latexmk").map_err(|failed| match failed {
        Failed::Attempt(error) => {
            Failed::Export(format!("Could not start latexmk. Install MacTeX or TeX Live. {error}"))
        }
        stopped => stopped,
    })?;
    let pdf = newer.join(marked).with_extension("pdf");
    if output.status.success() && pdf.is_file() {
        // Unwritten, it only costs the next build its head start.
        let _ = fs::write(pdf.with_extension(FINISHED), "");
        return Ok(Ok(pdf));
    }
    let log = commands::combined_output(&output);
    Ok(Err(parse_diagnostics(&log).into_iter().find(|diagnostic| diagnostic.level == "error")))
}
