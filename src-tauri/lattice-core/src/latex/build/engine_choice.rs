//! What a build says about the engine its document is built with:
//! the messages that call for another one.

use super::super::aux_files;
use super::super::build_log::advice;
use super::super::engine_mismatch::PDFTEX_ONLY_CODE;
use crate::latex::BuildResult;
use crate::models::Diagnostic;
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
        if code == PDFTEX_ONLY_CODE && rc {
            diagnostic.message = diagnostic.message.replace(
                "Switch the project to pdfLaTeX to build it.",
                "The project's latexmkrc may pick the engine; check its engine setting.",
            );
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
    use crate::latex::engine_args::engine_args;
    use crate::test_support::TempDir;

    /// The approved engine plan: under a project's latexmkrc a choice is
    /// passed only as the default the file may override. This checks the
    /// arguments, not what latexmk then runs.
    #[test]
    fn under_an_rc_file_a_choice_is_passed_only_as_a_default() {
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
