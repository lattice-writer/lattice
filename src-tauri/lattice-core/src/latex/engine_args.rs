//! The latexmk options that pick a project's engine and say what its
//! documents may run.

use crate::models::ProjectManifest;
use crate::project;
use std::path::Path;

pub(super) fn latexmk_pdf_default(engine: &str) -> &'static str {
    match project::latexmk_engine_arg(engine) {
        "-pdfxe" => "$pdf_mode ||= 5;",
        "-pdflua" => "$pdf_mode ||= 4;",
        _ => "$pdf_mode ||= 1;",
    }
}

/// How latexmk typesets the project's documents: its engine, and whether
/// they may run shell commands.
pub(super) fn engine_args(root: &Path, manifest: &ProjectManifest) -> Vec<&'static str> {
    let mut args = if project::has_latexmkrc(root) {
        // An rc file may only define asset rules, leaving latexmk's default
        // DVI target active. -e runs after rc loading: supply a PDF default
        // without overriding an explicitly configured PDF pipeline.
        vec!["-e", latexmk_pdf_default(&manifest.engine)]
    } else {
        vec![project::latexmk_engine_arg(&manifest.engine)]
    };
    // TeX Live defaults to restricted \write18 when neither flag is passed,
    // which still blocks TikZ externalization, minted 2.x, and other external
    // tools unless `-shell-escape` is passed explicitly.
    args.push(if manifest.trusted { "-shell-escape" } else { "-no-shell-escape" });
    args
}
