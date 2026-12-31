//! Which rc files a latexmk run reads. It is told `-norc` (`commands::command`),
//! so here the system's and the user's own are named again, found as latexmk
//! finds them, and the project's only where the writer allowed it
//! (`project::rc_consent`).

use super::build_log::advice;
use crate::models::Diagnostic;
use crate::project;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Add the rc files a run in `run`, a project `project` or a copy of it, may
/// read, in the order latexmk reads them.
pub(super) fn read(command: &mut Command, project: &Path, run: &Path) {
    let own = own_files(&env, cfg!(windows));
    for file in &own {
        command.arg("-r").arg(file);
    }
    let Some(rc) = project::approved_latexmkrc(project, run) else { return };
    // In the user's home folder the two are one file, read already.
    let same =
        |file: &PathBuf| std::fs::canonicalize(file).ok() == std::fs::canonicalize(&rc.source).ok();
    if !own.iter().any(same) {
        command.arg("-r").arg(rc.snapshot);
    }
}

fn env(name: &str) -> Option<OsString> {
    #[cfg(test)]
    if let Some(value) = tests::stand_in(name) {
        return Some(value);
    }
    std::env::var_os(name)
}

/// The system rc file and the user's: the first that exists of each list in
/// latexmk's own search.
fn own_files(env: &dyn Fn(&str) -> Option<OsString>, windows: bool) -> Vec<PathBuf> {
    let first = |files: Vec<PathBuf>| files.into_iter().find(|file| file.is_file());
    let system = match env("LATEXMKRCSYS") {
        Some(file) => vec![PathBuf::from(file)],
        None if windows => {
            vec!["C:/latexmk/LatexMk".into(), "C:/latexmk/latexmkrc".into()]
        }
        None => ["LatexMk", "latexmkrc"]
            .iter()
            .flat_map(|name| {
                [
                    "/etc",
                    "/opt/local/share/latexmk",
                    "/usr/local/share/latexmk",
                    "/usr/local/lib/latexmk",
                ]
                .map(|folder| Path::new(folder).join(name))
            })
            .collect(),
    };
    let home = env(if windows { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
    let config =
        env("XDG_CONFIG_HOME").map(PathBuf::from).filter(|folder| folder.exists()).or_else(|| {
            home.as_ref().map(|home| home.join(".config")).filter(|folder| folder.is_dir())
        });
    let user = config
        .map(|folder| folder.join("latexmk/latexmkrc"))
        .into_iter()
        .chain(home.map(|home| home.join(".latexmkrc")))
        .collect();
    first(system).into_iter().chain(first(user)).collect()
}

/// Say that the project's rc file did not run. `ask` marks bytes nobody has
/// answered about, which the apps also ask about on their own.
pub(super) fn report(root: &Path, diagnostics: &mut Vec<Diagnostic>) {
    let Some(refused) = project::latexmkrc_refusal(root) else { return };
    let (level, ask) = if refused.unanswered { ("warning", "true") } else { ("info", "false") };
    let message = format!(
        "The project's {} did not run, because it can run any program on this computer.",
        refused.file
    );
    let params = [("file", refused.file), ("version", &refused.version), ("ask", ask)];
    diagnostics.insert(0, advice(level, "latexmkrc-not-run", &params, message));
}

#[cfg(test)]
pub(crate) mod tests;
