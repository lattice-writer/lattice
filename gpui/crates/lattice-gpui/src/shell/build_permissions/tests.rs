//! The review's rule for the Allow buttons: a click gives only what was drawn,
//! to the project it was drawn for, and other messages offer nothing.

use std::path::{Path, PathBuf};

use lattice_core::models::Diagnostic;

use super::Permission;

fn built() -> (PathBuf, String) {
    (PathBuf::from("/papers/attention"), "3f1c9a2e".to_string())
}

fn message(code: Option<&'static str>, params: &[(&str, &str)]) -> Diagnostic {
    Diagnostic {
        file: Some("main.tex".to_string()),
        line: Some(4),
        column: None,
        end_line: None,
        end_column: None,
        level: "error".to_string(),
        message: "Package minted Error: You must invoke LaTeX with the -shell-escape flag."
            .to_string(),
        code,
        params: params
            .iter()
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect(),
    }
}

#[test]
fn a_button_gives_only_what_its_message_asked_for() {
    let rc = message(
        Some("latexmkrc-not-run"),
        &[("version", "9b1c"), ("ask", "false")],
    );
    let offered = Permission::asked_by(&rc, &built(), "main.tex").unwrap();
    assert_eq!(offered.version.as_deref(), Some("9b1c"));
    assert_eq!(offered.document, "main.tex");

    let escape = message(None, &[("shellEscape", "true")]);
    assert_eq!(
        Permission::asked_by(&escape, &built(), "main.tex")
            .unwrap()
            .version,
        None
    );

    for unrelated in [
        message(None, &[]),
        message(Some("latexmkrc-not-copied"), &[("file", "latexmkrc")]),
    ] {
        assert_eq!(Permission::asked_by(&unrelated, &built(), "main.tex"), None);
    }
}

#[test]
fn a_button_drawn_for_another_project_does_nothing() {
    let escape = message(None, &[("shellEscape", "true")]);
    let offered = Permission::asked_by(&escape, &built(), "main.tex").unwrap();
    let (root, id) = built();
    assert!(offered.is_for(&root, &id));
    assert!(!offered.is_for(Path::new("/papers/other"), &id));
    // Another project now in the same folder.
    assert!(!offered.is_for(&root, "77d0e4b1"));
}
