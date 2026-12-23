//! What a build says and does about the engine its document is built with:
//! a PDF another engine left, and the messages that call for another one.

use super::super::aux_files;
use super::super::build_log::advice;
use super::super::engine_mismatch::PDFTEX_ONLY_CODE;
use super::super::shown_pdf;
use crate::latex::BuildResult;
use crate::models::{Diagnostic, ProjectManifest};
use crate::project;
use std::fs::File;
use std::io::Read;
use std::path::Path;

/// What xeCJK stops with under pdfLaTeX or LuaLaTeX (xeCJK.sty).
const XECJK_NEEDS_XETEX: &str = "The xeCJK package requires XeTeX";
/// What fontspec stops with under pdfLaTeX (fontspec.sty). Either of two
/// engines satisfies it, so none is picked for the writer.
const FONTSPEC_NEEDS_UNICODE: &str = "fontspec package requires either XeTeX or LuaTeX";

const XECJK_CODE: &str = "xecjk-needs-xetex";
const FONTSPEC_CODE: &str = "fontspec-needs-unicode-engine";

/// The engine that wrote TeX's log of `document`, by the log's first line.
pub(crate) fn engine_of_log(root: &Path, document: &str) -> Option<&'static str> {
    let mut banner = [0; 64];
    let mut log = File::open(aux_files::file(root, document, "log")).ok()?;
    let read = log.read(&mut banner).ok()?;
    let banner = String::from_utf8_lossy(&banner[..read]);
    [("This is pdfTeX", "pdf"), ("This is XeTeX", "xelatex"), ("This is Lua", "lualatex")]
        .into_iter()
        .find_map(|(start, engine)| banner.starts_with(start).then_some(engine))
}

fn differs(engine: &str, manifest: &ProjectManifest) -> bool {
    project::latexmk_engine_arg(engine) != project::latexmk_engine_arg(&manifest.engine)
}

/// Whether `pdf` must not be shown as `document`'s: the build that wrote it
/// was asked for another engine than the one chosen now, or nothing says what
/// wrote it and the document has an engine of its own. An rc file may still
/// pick the engine, so what was asked decides, and the next build settles it.
/// Only where documents have engines of their own.
pub(crate) fn shows_another_engine(root: &Path, document: &str, pdf: &Path) -> bool {
    pdf.is_file()
        && project::uses_document_engines(root)
        && project::read_manifest_for(root, document).is_ok_and(
            |manifest| match shown_pdf::typeset(root, document, pdf) {
                Some(typeset) => differs(&typeset.asked, &manifest),
                None => project::document_engine(root, document).is_ok_and(|own| own.is_some()),
            },
        )
}

/// Whether latexmk must typeset `document` again although its sources are
/// unchanged: the PDF may be another engine's than the one `manifest` builds
/// it with.
pub(super) fn typeset_by_another_engine(
    root: &Path, manifest: &ProjectManifest, document: &str,
) -> bool {
    let pdf = root.join(document).with_extension("pdf");
    if !pdf.is_file() {
        return false;
    }
    match shown_pdf::typeset(root, document, &pdf) {
        Some(typeset) => differs(&typeset.asked, manifest),
        None => project::uses_document_engines(root),
    }
}

/// The engine the PDF of `document` shows it builds with, under an rc file
/// that alone knows: `None` until a build asked for the chosen engine has
/// written one.
pub(crate) fn engine_under_rc(root: &Path, document: &str) -> Option<String> {
    let manifest = project::read_manifest_for(root, document).ok()?;
    let pdf = root.join(document).with_extension("pdf");
    let typeset = shown_pdf::typeset(root, document, &pdf)?;
    typeset.used.filter(|_| !differs(&typeset.asked, &manifest))
}

/// Give the engine errors in a build of `document` the codes and facts the
/// interface offers its one-click answers from. `log` is latexmk's output,
/// `tex_log` TeX's log file.
pub(super) fn explain(
    root: &Path, document: &str, log: &str, tex_log: &str, diagnostics: &mut Vec<Diagnostic>,
) {
    let said = |text: &str| log.contains(text) || tex_log.contains(text);
    for (phrase, package, code, message) in [
        (
            XECJK_NEEDS_XETEX,
            "xeCJK",
            XECJK_CODE,
            "The xeCJK package needs XeLaTeX. Build this document with XeLaTeX.",
        ),
        (
            FONTSPEC_NEEDS_UNICODE,
            "fontspec",
            FONTSPEC_CODE,
            "The fontspec package needs XeLaTeX or LuaLaTeX. Choose an engine for this document.",
        ),
    ] {
        if !said(phrase) {
            continue;
        }
        let explained = advice("error", code, &[("document", document)], message.to_string());
        match diagnostics.iter_mut().find(|diagnostic| {
            diagnostic.code.is_none()
                && diagnostic.level == "error"
                && diagnostic.message.contains(package)
        }) {
            // Keeps the file and line TeX gave.
            Some(diagnostic) => {
                diagnostic.code = explained.code;
                diagnostic.params = explained.params;
                diagnostic.message = explained.message;
            }
            None => diagnostics.insert(0, explained),
        }
    }
    let rc = project::has_latexmkrc(root);
    let own = project::uses_document_engines(root);
    for diagnostic in diagnostics {
        let Some(code) = diagnostic.code else { continue };
        if ![XECJK_CODE, FONTSPEC_CODE, PDFTEX_ONLY_CODE].contains(&code) {
            continue;
        }
        if rc {
            diagnostic.params.insert("rc", "true".to_string());
        }
        if code == PDFTEX_ONLY_CODE && own {
            diagnostic.params.insert("document", document.to_string());
            diagnostic.message = diagnostic
                .message
                .replace("Switch the project to pdfLaTeX", "Switch this document to pdfLaTeX");
        }
    }
}

/// The notes a finished build adds about its document's engine: a choice an
/// outside rename left behind, or one the project's rc file overrode.
pub(super) fn report(root: &Path, result: &mut BuildResult) {
    let document = result.root_document.clone();
    let Ok(choice) = project::document_engine(root, &document) else { return };
    match choice {
        Some(chosen) => {
            let used = engine_of_log(root, &document);
            if let Some(used) = used.filter(|used| project::has_latexmkrc(root) && *used != chosen)
            {
                result.diagnostics.push(advice(
                    "warning",
                    "engine-overridden-by-rc",
                    &[("chosen", engine_label(&chosen)), ("used", engine_label(used))],
                    format!(
                        "This build used {}, not the {} chosen for this document: the project's latexmkrc picks the engine.",
                        engine_label(used),
                        engine_label(&chosen)
                    ),
                ));
            }
        }
        None => {
            let unmatched = project::unmatched_document_engines(root).unwrap_or_default();
            let Some(lost) = unmatched.first() else { return };
            result.diagnostics.push(advice(
                "info",
                "engine-choice-unmatched",
                &[("document", &lost.document), ("engine", engine_label(&lost.engine))],
                format!(
                    "{} was chosen for the file that was at {}. If that document was renamed, choose its engine again from the engine menu.",
                    engine_label(&lost.engine),
                    lost.document
                ),
            ));
        }
    }
}

fn engine_label(engine: &str) -> &'static str {
    match engine {
        "xelatex" => "XeLaTeX",
        "lualatex" => "LuaLaTeX",
        _ => "pdfLaTeX",
    }
}

#[cfg(test)]
mod tests {
    use crate::latex::build::engine_args;
    use crate::test_support::TempDir;

    /// The approved engine plan: a project's latexmkrc outranks any choice,
    /// which is then only the default it may leave in place.
    #[test]
    fn an_rc_file_outranks_the_chosen_engine() {
        for (engine, flag, default) in [
            ("pdf", "-pdf", "$pdf_mode ||= 1;"),
            ("xelatex", "-pdfxe", "$pdf_mode ||= 5;"),
            ("lualatex", "-pdflua", "$pdf_mode ||= 4;"),
        ] {
            for trusted in [false, true] {
                let root = TempDir::new("engine-rc-rule");
                let mut manifest = crate::project::default_manifest("paper");
                (manifest.engine, manifest.trusted) = (engine.to_string(), trusted);
                assert_eq!(engine_args(&root, &manifest)[0], flag);
                root.write("latexmkrc", "$pdf_mode = 1;");
                assert_eq!(engine_args(&root, &manifest)[..2], ["-e", default]);
            }
        }
    }
}
