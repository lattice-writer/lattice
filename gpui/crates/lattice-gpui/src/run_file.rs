//! Which files the strip's chip runs, and the command each one runs with:
//! the writer's own (kept in the app's settings by project folder and path,
//! never read from the project) or lattice-core's default for the file.

use std::{
    path::Path,
    sync::Mutex,
    time::{Duration, Instant},
};

use gpui::{App, AppContext as _};
use lattice_core::{
    project::is_typst_path,
    run_file::{Facts, RunKind, default_template, kind_of, login_shell_has},
};

/// How long a look at the login shell's search path for `uv` is believed.
const UV_FRESH: Duration = Duration::from_secs(60);

static UV: Mutex<UvLook> = Mutex::new(UvLook {
    at: None,
    found: None,
    looking: false,
});

struct UvLook {
    at: Option<Instant>,
    found: Option<bool>,
    looking: bool,
}

/// Whether the file is one the chip runs: a code file, or any file the writer
/// gave a command. Documents (`.tex`, `.typ`) always build.
pub fn is_runnable(root: &Path, relative: &str, cx: &App) -> bool {
    runnable(relative, stored_command(root, relative, cx).is_some())
}

fn runnable(relative: &str, has_command: bool) -> bool {
    !is_document(relative) && (kind_of(relative).is_some() || has_command)
}

/// A LaTeX or Typst file: it builds, and no run command is kept for it.
pub fn is_document(relative: &str) -> bool {
    let lower = relative.to_ascii_lowercase();
    lower.ends_with(".tex") || is_typst_path(&lower)
}

/// ⌘R's label in menus.
#[cfg(target_os = "macos")]
pub const SHORTCUT_LABEL: &str = "⌘R";
#[cfg(not(target_os = "macos"))]
pub const SHORTCUT_LABEL: &str = "Ctrl+R";

/// The command the writer chose for the file, if any.
pub fn stored_command(root: &Path, relative: &str, cx: &App) -> Option<String> {
    crate::settings::get(cx)
        .run_command(&root.to_string_lossy(), relative)
        .map(str::to_owned)
}

/// What the login shell's search path said about `uv` the last time it was
/// asked; `None` before the first answer.
pub fn uv_known() -> Option<bool> {
    UV.lock().ok()?.found
}

/// Ask the login shell about `uv` in the background, unless it was asked
/// within the last minute.
pub fn look_for_uv(cx: &App) {
    {
        let Ok(mut look) = UV.lock() else { return };
        if look.looking || look.at.is_some_and(|at| at.elapsed() < UV_FRESH) {
            return;
        }
        look.looking = true;
    }
    cx.background_spawn(async {
        ask_login_shell();
    })
    .detach();
}

/// Ask the login shell whether it finds `uv` and keep the answer, which the
/// card, the Edit dialog and Run all read, so they name the same command.
/// Blocks up to the shell's read timeout.
fn ask_login_shell() -> Option<bool> {
    let shell = lattice_core::terminal::shell_launch().program;
    let found = login_shell_has(&shell, "uv");
    if let Ok(mut look) = UV.lock() {
        look.looking = false;
        look.at = Some(Instant::now());
        if found.is_some() {
            look.found = found;
        }
    }
    found
}

/// The command the file runs with when the writer chose none, from what the
/// project holds and what `uv_known` says. `None` for a file with no default
/// (a remembered command on a file of no known kind).
pub fn default_command(root: &Path, relative: &str) -> Option<String> {
    let kind: RunKind = kind_of(relative)?;
    let facts = Facts::read(root, relative, uv_known().unwrap_or(false));
    Some(default_template(kind, relative, &facts))
}

/// The command to run: the writer's, else the default, asking the login
/// shell about `uv` now (blocking, up to 5 s: call it off the main thread).
pub fn resolve_blocking(root: &Path, relative: &str, stored: Option<String>) -> Option<String> {
    if let Some(stored) = stored {
        return Some(stored);
    }
    let kind = kind_of(relative)?;
    let uv_matters = kind == RunKind::Python && Facts::read(root, relative, false).uv_project;
    let uv = uv_matters && uv_known().or_else(ask_login_shell).unwrap_or(false);
    let facts = Facts::read(root, relative, uv);
    Some(default_template(kind, relative, &facts))
}

/// The family of the login shell the command is typed into.
pub fn shell_family() -> lattice_core::run_file::ShellFamily {
    lattice_core::run_file::shell_family(&lattice_core::terminal::shell_launch().program)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stored_command_makes_any_file_runnable_but_never_a_document() {
        assert!(runnable("a.py", false));
        assert!(runnable("notes.txt", true));
        assert!(!runnable("notes.txt", false));
        assert!(!runnable("main.tex", true));
        assert!(!runnable("sub/Deck.TYP", true));
    }
}
