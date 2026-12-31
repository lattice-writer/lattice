//! The latexmk options that pick a project's engine and say what its
//! documents may run.

use crate::models::{Diagnostic, ProjectManifest};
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

/// What minted, auto-pst-pdf, TikZ's externalization and svg say, in their own
/// words, when shell escape is what they lack. A message that only mentions it
/// (a missing file of that name, a note that it is off) is not one, since the
/// apps offer to let the project run any program beside these.
const WANTS_SHELL_ESCAPE: [&str; 4] = [
    "invoke LaTeX with the -shell-escape flag",
    "\"shell escape\" (or \"write18\") is not enabled",
    "verify that you have enabled system calls",
    "You didn't enable `shell escape'",
];

/// Mark those messages of a build of `document`, where shell escape is off.
pub(super) fn offer_shell_escape(root: &Path, document: &str, diagnostics: &mut [Diagnostic]) {
    let mut wanting = diagnostics
        .iter_mut()
        .filter(|item| {
            item.level == "error"
                && WANTS_SHELL_ESCAPE.iter().any(|words| item.message.contains(words))
        })
        .peekable();
    // Offered only where the setting is read and says off.
    if wanting.peek().is_none()
        || !matches!(
            project::read_manifest_for(root, document),
            Ok(manifest) if !manifest.trusted
        )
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::latex::build_log::parse_diagnostics as parse;
    use crate::test_support::TempDir;

    /// The approved plan's button is for a build that failed for lack of shell
    /// escape; the lines are as the packages print them.
    #[test]
    fn only_a_message_that_lacks_shell_escape_offers_it() {
        let root = TempDir::new("shell-escape-offer");
        project::write_manifest(&root, &project::default_manifest("paper")).unwrap();
        let log = [
            "./main.tex:4: Package minted Error: You must invoke LaTeX with the -shell-escape flag.",
            "./main.tex:3: Package auto-pst-pdf Error: \"shell escape\" (or \"write18\") is not enabled:",
            "Package minted Warning: invoke LaTeX with the -shell-escape flag to refresh.",
            "./main.tex:9: LaTeX Error: File `write18.sty' not found.",
        ]
        .join("\n\n");
        let offered = || {
            let mut diagnostics = parse(&log);
            let warned = diagnostics.iter().any(|item| item.level == "warning");
            assert!(warned, "{diagnostics:?}");
            offer_shell_escape(&root, "main.tex", &mut diagnostics);
            let lines = diagnostics
                .iter()
                .filter(|item| item.params.contains_key("shellEscape"))
                .map(|item| item.line);
            lines.collect::<Vec<_>>()
        };
        assert_eq!(offered(), [Some(4), Some(3)]);
        let settings = project::ManifestSettings {
            trusted: Some(true),
            ..project::ManifestSettings::default()
        };
        project::update_manifest_settings(&root, settings).unwrap();
        assert_eq!(offered(), []);
    }
}
