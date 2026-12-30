//! The latexmk options that pick a project's engine and say what its
//! documents may run.

use crate::models::ProjectManifest;
use crate::project;
use std::path::Path;
use std::process::Command;

/// TeX's restricted shell escape, what every build without the user's
/// permission runs with: only the programs the TeX distribution lists as
/// safe, among them `repstopdf`, without which an EPS figure prints as its
/// file name.
pub(super) const RESTRICTED_SHELL: &str = "-shell-restricted";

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
    // Named either way: with neither flag the user's TeX configuration
    // decides, and it may run anything.
    args.push(if manifest.trusted { "-shell-escape" } else { RESTRICTED_SHELL });
    args
}

/// Puts [`engine_args`] on a latexmk command. An untrusted project's run is
/// also held to restricted shell escape where the flag cannot reach: an rc
/// file's engine command without `%O` drops it, and the engine then reads
/// `shell_escape` before the user's configuration.
pub(super) fn set_engine<'a>(
    command: &'a mut Command, root: &Path, manifest: &ProjectManifest,
) -> &'a mut Command {
    if !manifest.trusted {
        command.env("shell_escape", "p");
    }
    command.args(engine_args(root, manifest))
}
