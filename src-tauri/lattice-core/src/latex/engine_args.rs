//! The latexmk options that pick a project's engine and say what its
//! documents may run.

use crate::models::{Diagnostic, ProjectManifest};
use crate::project;
use regex::Regex;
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
/// `rc` says whether the run reads a project rc file.
pub(super) fn engine_args(rc: bool, manifest: &ProjectManifest) -> Vec<&'static str> {
    let mut args = if rc {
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

/// Mark the messages of a build of `document` that say it needs shell escape,
/// where it is off, so the apps can offer to turn it on beside them. The
/// words are the packages' own: minted, svg, auto-pst-pdf and TikZ's
/// externalization.
pub(super) fn offer_shell_escape(root: &Path, document: &str, diagnostics: &mut [Diagnostic]) {
    let needs = Regex::new(r"(?i)shell[- ]?escape|write18|enabled system calls").unwrap();
    let mut wanting = diagnostics
        .iter_mut()
        .filter(|item| item.level != "info" && needs.is_match(&item.message))
        .peekable();
    if wanting.peek().is_none()
        || project::read_manifest_for(root, document).is_ok_and(|manifest| manifest.trusted)
    {
        return;
    }
    for diagnostic in wanting {
        diagnostic.params.insert("shellEscape", "true".to_string());
    }
}

/// Puts [`engine_args`] on a latexmk command. An untrusted project's run is
/// also held to restricted shell escape where the flag cannot reach: an rc
/// file's engine command without `%O` drops it, and the engine then reads
/// `shell_escape` before the user's configuration.
pub(super) fn set_engine<'a>(
    command: &'a mut Command, rc: bool, manifest: &ProjectManifest,
) -> &'a mut Command {
    if !manifest.trusted {
        command.env("shell_escape", "p");
    }
    command.args(engine_args(rc, manifest))
}
