//! What a build says and does about the engine its document is built with:
//! a PDF another engine left, and the messages that call for another one.

use super::super::aux_files;
use super::super::build_log::advice;
use super::super::engine_mismatch::PDFTEX_ONLY_CODE;
use crate::latex::BuildResult;
use crate::models::{Diagnostic, ProjectManifest};
use crate::project;
use crate::project_fs::ProjectDir;
use crate::util::sha256_hex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

/// Which engine typeset each document's PDF, by the PDF's hash. TeX's log
/// alone cannot say: a later build overwrites it and may write no PDF.
const RECORDS: &str = ".research/cache/build-pdf-engines.json";

#[derive(Serialize, Deserialize)]
struct Typeset {
    sha256: String,
    engine: String,
}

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

fn records(root: &Path) -> BTreeMap<String, Typeset> {
    let raw = fs::read(root.join(RECORDS)).unwrap_or_default();
    serde_json::from_slice(&raw).unwrap_or_default()
}

/// Note which engine wrote the PDF beside `document`, by the log that goes
/// with it. Called before latexmk, while the log is still the PDF's, and
/// after it; bytes already noted keep their engine.
pub(super) fn record(root: &Path, document: &str) {
    if !project::uses_document_engines(root) {
        return;
    }
    let Ok(bytes) = fs::read(root.join(document).with_extension("pdf")) else { return };
    let sha256 = sha256_hex(bytes);
    let mut records = records(root);
    if records.get(document).is_some_and(|known| known.sha256 == sha256) {
        return;
    }
    let Some(engine) = engine_of_log(root, document) else { return };
    records.insert(document.to_string(), Typeset { sha256, engine: engine.to_string() });
    let Ok(json) = serde_json::to_vec_pretty(&records) else { return };
    // Through the project's handle, which writes through no link a clone holds.
    let written = ProjectDir::open(root).and_then(|dir| dir.atomic_write(RECORDS, &json));
    if let Err(error) = written {
        log::warn!("could not note the engine of {document}'s PDF: {error}");
    }
}

/// The engine that wrote `pdf`, a PDF of `document` or a copy of one.
fn engine_of_pdf(root: &Path, document: &str, pdf: &Path) -> Option<String> {
    let sha256 = sha256_hex(fs::read(pdf).ok()?);
    records(root)
        .remove(document)
        .filter(|known| known.sha256 == sha256)
        .map(|known| known.engine)
        .or_else(|| engine_of_log(root, document).map(str::to_string))
}

fn differs(engine: &str, manifest: &ProjectManifest) -> bool {
    project::latexmk_engine_arg(engine) != project::latexmk_engine_arg(&manifest.engine)
}

/// Whether `pdf` must not be shown as `document`'s: another engine than the
/// one chosen for it now wrote it. Only where documents have engines of their
/// own, and never with an rc file, which picks its own.
pub(crate) fn shows_another_engine(root: &Path, document: &str, pdf: &Path) -> bool {
    pdf.is_file()
        && project::uses_document_engines(root)
        && !project::has_latexmkrc(root)
        && project::read_manifest_for(root, document).is_ok_and(|manifest| {
            engine_of_pdf(root, document, pdf).is_some_and(|engine| differs(&engine, &manifest))
        })
}

/// Whether the PDF of `document` may be another engine's than the one
/// `manifest` builds it with. Never with an rc file, which picks its own.
pub(super) fn typeset_by_another_engine(
    root: &Path, manifest: &ProjectManifest, document: &str,
) -> bool {
    let pdf = root.join(document).with_extension("pdf");
    if project::has_latexmkrc(root) || !pdf.is_file() {
        return false;
    }
    match engine_of_pdf(root, document, &pdf) {
        Some(engine) => differs(&engine, manifest),
        // Cleaned files keep the PDF and lose the log that says whose it is.
        None => project::uses_document_engines(root),
    }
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
                    "{} was chosen for {}, which is no longer there. If that document was renamed, choose its engine again from the engine menu.",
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
