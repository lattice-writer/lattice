//! Building the marked document with latexmk, as the paper is built.

use super::super::build_log::parse_diagnostics;
use super::super::engine_args::set_engine;
use super::super::{latexmk, project_programs, search_paths};
use super::guard::BUILD_LIMITS;
use super::{Failed, Runner, CANCELLED};
use crate::commands;
use crate::models::{Diagnostic, ProjectManifest};
use std::fs;
use std::path::{Path, PathBuf};

/// The extension of the empty file a build that succeeded leaves beside its outputs.
pub(super) const FINISHED: &str = "finished";

/// Outputs the next build does not start from: each is written whole again.
const NOT_KEPT: [&str; 6] = ["tex", "pdf", "gz", "log", "xdv", FINISHED];

/// A marked build TeX did not finish.
pub(super) struct Unbuilt {
    /// The first error the log names, if it names one.
    pub(super) error: Option<Diagnostic>,
    /// It read an earlier build's outputs, which may be all that stopped it.
    pub(super) from_earlier: bool,
}

/// Before a build of `marked`: unless the last one there succeeded, replace
/// the outputs it left (`main-changes.*`, but not the `.tex`) with the copy
/// `keep_finished` made of the last ones that did, or with nothing when there
/// is none. Review mode keeps its folder between builds, and TeX killed while
/// writing leaves an `.aux` cut mid-command, which stops every later run at
/// `\begin{document}` before it can be written again (#2162). Starting from
/// nothing instead takes every pass again, after each save during a build.
///
/// Success is what is recorded, and taken back here before TeX runs: nothing
/// is left to clean up when a build is killed, which also happens as Lattice
/// quits, and the build that replaced it may be writing here by then.
///
/// Whether the build will read an earlier one's outputs.
pub(super) fn discard_unfinished(newer: &Path, marked: &str) -> bool {
    let document = newer.join(marked);
    if fs::remove_file(document.with_extension(FINISHED)).is_ok() {
        return true;
    }
    let (Some(folder), Some(stem)) = (document.parent(), document.file_stem()) else {
        return false;
    };
    let outputs = format!("{}.", stem.to_string_lossy());
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        if entry.file_name().to_string_lossy().starts_with(&outputs) && entry.path() != document {
            let _ = fs::remove_file(entry.path());
        }
    }
    let mut restored = false;
    for entry in fs::read_dir(kept_folder(&document)).into_iter().flatten().flatten() {
        restored |= fs::copy(entry.path(), folder.join(entry.file_name())).is_ok();
    }
    restored
}

/// Where the copy of `document`'s last finished outputs is: a hidden folder
/// beside it.
fn kept_folder(document: &Path) -> PathBuf {
    let stem = document.file_stem().unwrap_or_default().to_string_lossy();
    document.with_file_name(format!(".{stem}-finished"))
}

/// Copy the outputs of a build of `document` that succeeded, for the build
/// after one that is stopped. Renamed into place once whole, so a copy cut
/// short is never built on; without one, that build only takes longer.
pub(super) fn keep_finished(document: &Path) -> std::io::Result<()> {
    let (Some(folder), Some(stem)) = (document.parent(), document.file_stem()) else {
        return Ok(());
    };
    let kept = kept_folder(document);
    let partial = folder.join(format!(".{}-partial", stem.to_string_lossy()));
    let _ = fs::remove_dir_all(&partial);
    fs::create_dir_all(&partial)?;
    let outputs = format!("{}.", stem.to_string_lossy());
    for entry in fs::read_dir(folder)?.flatten() {
        let (name, path) = (entry.file_name(), entry.path());
        let extension = path.extension().unwrap_or_default().to_string_lossy();
        if name.to_string_lossy().starts_with(&outputs) && !NOT_KEPT.contains(&&*extension) {
            fs::copy(&path, partial.join(name))?;
        }
    }
    let _ = fs::remove_dir_all(&kept);
    fs::rename(&partial, &kept)
}

/// Drop that copy once a build of `document` fails: it may be why (an `.aux`
/// naming a command of a package since removed), so the next starts afresh.
pub(super) fn forget_finished(document: &Path) {
    let _ = fs::remove_dir_all(kept_folder(document));
}

/// Build the marked document in the newer version's folder, as the paper is
/// built; the PDF's path, or why TeX did not finish. `Err` only when latexmk
/// could not start or was stopped.
pub(super) fn build_marked(
    run: &Runner, newer: &Path, marked: &str, manifest: &ProjectManifest,
) -> Result<Result<PathBuf, Unbuilt>, Failed> {
    let from_earlier = discard_unfinished(newer, marked);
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
        // Out of time or memory, as when TeX loops; a cancelled one says nothing.
        Failed::Export(reason) if reason != CANCELLED => {
            forget_finished(&newer.join(marked));
            Failed::Export(reason)
        }
        stopped => stopped,
    })?;
    let pdf = newer.join(marked).with_extension("pdf");
    if output.status.success() && pdf.is_file() {
        // Unwritten, it only costs the next build its head start.
        let _ = fs::write(pdf.with_extension(FINISHED), "");
        let _ = keep_finished(&newer.join(marked));
        return Ok(Ok(pdf));
    }
    let log = commands::combined_output(&output);
    let error = parse_diagnostics(&log).into_iter().find(|diagnostic| diagnostic.level == "error");
    Ok(Err(Unbuilt { error, from_earlier }))
}

#[cfg(test)]
mod tests {
    use super::super::{build_repairing, ChangesExports, Versions};
    use super::*;
    use crate::project;
    use crate::test_support::TempDir;

    #[test]
    fn only_a_finished_build_s_outputs_are_built_on() {
        let newer = TempDir::new("changes-unfinished");
        let outputs = ["main-changes.aux", "main-changes.fdb_latexmk", "main-changes.synctex.gz"];
        let others = ["main-changes.tex", "main.aux", "main-changes-notes.tex"];
        for name in outputs.iter().chain(&others) {
            newer.write(&format!("paper/{name}"), "x");
        }
        let there = |name: &&str| newer.join("paper").join(name).is_file();

        // After a build that succeeded latexmk goes on from its outputs, once.
        newer.write("paper/main-changes.finished", "");
        assert!(discard_unfinished(&newer, "paper/main-changes.tex"));
        assert!(outputs.iter().chain(&others).all(there));

        // That build never said it finished.
        assert!(!discard_unfinished(&newer, "paper/main-changes.tex"));
        assert!(!outputs.iter().any(there), "an unfinished build's output was kept");
        assert!(others.iter().all(there), "a file that is not the build's was removed");
    }

    /// #2162: TeX writes its `.aux` a block at a time, so a build stopped by a
    /// newer edit leaves one cut mid-command. Review mode keeps the folder, and
    /// TeX read that `.aux` at `\begin{document}` and stopped, every time after.
    #[cfg(unix)]
    #[test]
    #[ignore = "requires a working pdfLaTeX installation"]
    fn a_build_stopped_while_tex_writes_does_not_break_the_next() {
        let newer = TempDir::new("changes-stopped");
        let manifest = project::default_manifest("paper");
        let paper = |body: &str| {
            format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}\n\\end{{document}}\n")
        };
        // Labels past one block of the .aux, then a loop until it is stopped.
        let label = "\\immediate\\write\\@auxout{\\string\\newlabel{a-long-label-\\number\\count255}{{1}{1}}}";
        let endless = format!("\\makeatletter\\count255=0\n\\loop{label}\\advance\\count255 by 1 \\ifnum\\count255<500\\repeat\n\\def\\forever{{\\forever}}\\forever");
        newer.write("main-changes.tex", paper(&endless));
        let (exports, capture) =
            (ChangesExports::default(), TempDir::new("changes-stopped-capture"));
        let aux = newer.join("main-changes.aux");
        std::thread::scope(|scope| {
            let export = exports.begin();
            let (exports, capture, newer, manifest) = (&exports, &capture, &newer, &manifest);
            let stopped = scope.spawn(move || {
                let run = Runner { exports, export, capture };
                matches!(
                    build_marked(&run, newer, "main-changes.tex", manifest),
                    Err(Failed::Export(reason)) if reason == CANCELLED
                )
            });
            let written = (0..1500).any(|_| {
                std::thread::sleep(std::time::Duration::from_millis(20));
                fs::metadata(&aux).is_ok_and(|meta| meta.len() > 4096)
            });
            exports.cancel();
            assert!(stopped.join().unwrap(), "the build was not stopped");
            assert!(written, "TeX never wrote its .aux");
        });
        assert!(!fs::read(&aux).unwrap().ends_with(b"\n"), "the .aux was not cut mid-line");

        newer.write("main-changes.tex", paper("The next edit."));
        let run = Runner { exports: &exports, export: exports.begin(), capture: &capture };
        match build_marked(&run, &newer, "main-changes.tex", &manifest) {
            Ok(Ok(pdf)) => {
                assert!(fs::read(&pdf).unwrap().starts_with(b"%PDF-"));
                assert!(pdf.with_extension(FINISHED).is_file(), "its success was not recorded");
            }
            Ok(Err(unbuilt)) => panic!("the next build failed: {:?}", unbuilt.error),
            Err(_) => panic!("the next build was stopped"),
        }
    }

    #[test]
    fn a_build_after_a_stopped_one_starts_from_the_last_finished_outputs() {
        let newer = TempDir::new("changes-kept");
        let document = newer.join("paper/main-changes.tex");
        let read = |name: &str| fs::read_to_string(newer.join("paper").join(name)).ok();
        for name in ["tex", "aux", "bbl", "pdf", "log", "synctex.gz"] {
            newer.write(&format!("paper/main-changes.{name}"), "whole");
        }
        keep_finished(&document).unwrap();

        // Stopped twice in a row: the copy is still there the second time.
        for _ in 0..2 {
            newer.write("paper/main-changes.aux", "cut");
            newer.write("paper/main-changes.toc", "cut");
            newer.write("paper/main-changes.tex", "edited");
            assert!(discard_unfinished(&newer, "paper/main-changes.tex"));
            assert_eq!(read("main-changes.aux").as_deref(), Some("whole"));
            assert_eq!(read("main-changes.bbl").as_deref(), Some("whole"));
            assert_eq!(read("main-changes.tex").as_deref(), Some("edited"));
            for gone in ["toc", "pdf", "log", "synctex.gz"] {
                assert_eq!(read(&format!("main-changes.{gone}")), None, "{gone} was put back");
            }
        }

        // A build that failed may have failed on the copy.
        forget_finished(&document);
        discard_unfinished(&newer, "paper/main-changes.tex");
        assert_eq!(read("main-changes.aux"), None);
    }

    /// The copy may be what stops TeX: here its `.aux` names a command the
    /// document no longer has. That build starts again from nothing.
    #[test]
    #[ignore = "requires a working pdfLaTeX installation"]
    fn kept_outputs_save_passes_and_go_when_they_stop_tex() {
        let newer = TempDir::new("changes-kept-tex");
        let capture = TempDir::new("changes-kept-tex-capture");
        let (exports, manifest) = (ChangesExports::default(), project::default_manifest("paper"));
        let run = Runner { exports: &exports, export: exports.begin(), capture: &capture };
        let versions = Versions { older: &newer, newer: &newer, document: "main.tex" };
        let build = |preamble: &str, body: &str| {
            let tex = format!("\\documentclass{{article}}\n{preamble}\n\\begin{{document}}\n\\tableofcontents\n\\section{{One}}\\label{{one}}\n{body} \\ref{{one}}\n\\end{{document}}\n");
            let built = build_repairing(&run, versions, tex, &manifest).is_ok();
            let log = fs::read_to_string(capture.join("latexmk.out")).unwrap()
                + &fs::read_to_string(capture.join("latexmk.err")).unwrap();
            (built, log.matches("of rule 'pdflatex'").count())
        };
        let stop = || {
            fs::remove_file(newer.join("main-changes.finished")).unwrap();
            newer.write("main-changes.aux", "\\relax\n\\newlabel{one}{{1");
        };
        let (built, cold) = build("", "Text.");
        assert!(built && cold > 1, "{cold} passes from nothing");
        stop();
        assert_eq!(build("", "Edited."), (true, 1), "the copy did not save the passes");

        let noted = "\\makeatletter\\def\\note{}\\AtBeginDocument{\\immediate\\write\\@auxout{\\string\\note}}\\makeatother";
        assert!(build(noted, "Text.").0);
        stop();
        assert!(build("", "Text.").0, "the copy's \\note failed the build");
    }
}
