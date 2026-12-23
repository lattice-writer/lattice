//! What a build says and does about the engine its document is built with:
//! a PDF another engine left, and the messages that call for another one.

use super::super::aux_files;
use super::super::build_log::advice;
use super::super::engine_mismatch::PDFTEX_ONLY_CODE;
use super::super::shown_pdf;
use crate::latex::BuildResult;
use crate::models::{Diagnostic, ProjectManifest};
use crate::project;
use crate::util::sha256_hex;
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

/// The project's rc files, as a build reads them: `None` without one.
pub(super) fn rc_digest(root: &Path) -> Option<String> {
    let read: Vec<Option<Vec<u8>>> =
        ["latexmkrc", ".latexmkrc"].map(|name| std::fs::read(root.join(name)).ok()).into();
    read.iter().any(Option::is_some).then(|| {
        let joined: Vec<u8> =
            read.into_iter().flat_map(|rc| [rc.unwrap_or_default(), vec![0]].concat()).collect();
        sha256_hex(joined)
    })
}

fn differs(engine: &str, manifest: &ProjectManifest) -> bool {
    project::latexmk_engine_arg(engine) != project::latexmk_engine_arg(&manifest.engine)
}

/// Whether a PDF typeset so is not what `manifest` and the project's rc files
/// build now: an rc file may pick the engine, so a changed one settles nothing
/// about an older PDF.
fn outdated(root: &Path, typeset: &shown_pdf::Typeset, manifest: &ProjectManifest) -> bool {
    differs(&typeset.asked, manifest) || typeset.rc != rc_digest(root)
}

/// Whether `pdf` must not be shown as `document`'s: the build that wrote it
/// was asked for another engine than the one chosen now or read other rc
/// files, or nothing says what wrote it and the document has an engine of its
/// own. Only where documents have engines of their own.
pub(crate) fn shows_another_engine(root: &Path, document: &str, pdf: &Path) -> bool {
    pdf.is_file()
        && project::uses_document_engines(root)
        && another_engines(root, document, shown_pdf::typeset(root, document, pdf))
}

/// [`shows_another_engine`] of bytes already read, for a reader that must
/// check the very bytes it hands on.
pub(crate) fn bytes_of_another_engine(root: &Path, document: &str, bytes: &[u8]) -> bool {
    project::uses_document_engines(root)
        && digest_of_another_engine(root, document, &sha256_hex(bytes))
}

/// [`bytes_of_another_engine`] of bytes known by their SHA-256.
pub(crate) fn digest_of_another_engine(root: &Path, document: &str, sha256: &str) -> bool {
    project::uses_document_engines(root) && {
        let typeset = shown_pdf::recorded(root, document, sha256).flatten();
        another_engines(root, document, typeset)
    }
}

fn another_engines(root: &Path, document: &str, typeset: Option<shown_pdf::Typeset>) -> bool {
    project::read_manifest_for(root, document).is_ok_and(|manifest| match typeset {
        Some(typeset) => outdated(root, &typeset, &manifest),
        None => project::document_engine(root, document).is_ok_and(|own| own.is_some()),
    })
}

/// Whether the PDF bytes a view holds of `document`, by their SHA-256, are
/// still its result. Where documents have engines of their own, bytes its
/// record does not know are not.
pub(crate) fn pdf_bytes_are_current(root: &Path, document: &str, sha256: &str) -> bool {
    !project::uses_document_engines(root)
        || shown_pdf::recorded(root, document, sha256)
            .is_some_and(|typeset| !another_engines(root, document, typeset))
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
        Some(typeset) => outdated(root, &typeset, manifest),
        None => project::uses_document_engines(root),
    }
}

/// The engine the PDF of `document` shows it builds with, under an rc file
/// that alone knows: `None` until a build asked for the chosen engine has
/// written one under the rc files as they are now.
pub(crate) fn engine_under_rc(root: &Path, document: &str) -> Option<String> {
    let manifest = project::read_manifest_for(root, document).ok()?;
    let pdf = root.join(document).with_extension("pdf");
    let typeset = shown_pdf::typeset(root, document, &pdf)?;
    typeset.used.clone().filter(|_| !outdated(root, &typeset, &manifest))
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
    use super::{engine_under_rc, rc_digest, shows_another_engine};
    use crate::latex::build::engine_args;
    use crate::latex::shown_pdf;
    use crate::project::{default_manifest, set_document_engine, write_manifest};
    use crate::test_support::TempDir;

    /// The approved engine plan: no result of another engine is reused. An rc
    /// file may pick the engine, so a PDF stands only for the rc it was built
    /// under.
    #[test]
    fn a_pdf_stands_only_for_the_rc_file_it_was_built_under() {
        let root = TempDir::new("engine-rc-pdf");
        write_manifest(&root, &default_manifest("paper")).unwrap();
        root.write("main.tex", "\\documentclass{article}");
        set_document_engine(&root, "main.tex", Some("pdf")).unwrap();
        root.write("latexmkrc", "$pdflatex = 'xelatex %O %S';");
        root.write("main.pdf", "%PDF-1.5 xetex");
        root.write("main.log", "This is XeTeX, Version 3");
        shown_pdf::authored(&root, "main.tex", "pdf", rc_digest(&root));
        let pdf = root.join("main.pdf");
        assert!(!shows_another_engine(&root, "main.tex", &pdf));
        assert_eq!(engine_under_rc(&root, "main.tex").as_deref(), Some("xelatex"));

        root.write("latexmkrc", "$pdflatex = 'lualatex %O %S';");
        assert!(shows_another_engine(&root, "main.tex", &pdf));
        assert_eq!(engine_under_rc(&root, "main.tex"), None);

        std::fs::remove_file(root.join("latexmkrc")).unwrap();
        assert!(shows_another_engine(&root, "main.tex", &pdf));
    }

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
