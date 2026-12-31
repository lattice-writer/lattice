//! Which rc files a latexmk run reads. It is told `-norc` (`commands::command`),
//! so here the system's and the user's own are named again, found as latexmk
//! finds them, and the project's only where the writer allowed it
//! (`project::rc_consent`).

use super::build_log::advice;
use crate::models::Diagnostic;
use crate::project::ProjectRc;
use crate::{platform_fs, project};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Add the rc files a run in `run`, a project `project` or a copy of it, may
/// read, in the order latexmk reads them, and say what became of the
/// project's.
pub(super) fn read(command: &mut Command, project: &Path, run: &Path) -> ProjectRc {
    // A home folder that is the project makes its rc file the user's too:
    // it is still the project's, read only as allowed.
    let theirs: Vec<_> = [project, run]
        .iter()
        .flat_map(|folder| [".latexmkrc", "latexmkrc"].map(|name| folder.join(name)))
        .collect();
    for file in own_files(&env, cfg!(windows)) {
        if !may_be_one_of(&file, &theirs) {
            command.arg("-r").arg(file);
        }
    }
    let rc = project::project_rc(project, run);
    if let ProjectRc::Run(snapshot) = &rc {
        command.arg("-r").arg(&**snapshot);
    }
    rc
}

/// Whether `file` could be one of `theirs`: by its own path, by where its
/// links lead, or as the same file under another name. So could one that
/// cannot be looked up.
fn may_be_one_of(file: &Path, theirs: &[PathBuf]) -> bool {
    if true {
        let id = |file: &Path| platform_fs::path_identity(file).ok();
        return id(file).is_some_and(|own| theirs.iter().any(|their| id(their) == Some(own)));
    }
    let look_up = |file: &Path| {
        let target = std::fs::canonicalize(file).ok()?;
        let identity = platform_fs::path_identity(&target).ok()?;
        Some((target, identity))
    };
    let Some((target, identity)) = look_up(file) else { return true };
    theirs.iter().any(|their| {
        their == file || look_up(their).is_some_and(|(t, i)| t == target || i == identity)
    })
}

fn env(name: &str) -> Option<OsString> {
    #[cfg(test)]
    if let Some(value) = tests::stand_in(name) {
        return Some(value);
    }
    std::env::var_os(name)
}

/// The system rc file and the user's: the first that exists of each list in
/// latexmk's own search. Absolute, because latexmk starts in another folder
/// than the one they were looked for from.
fn own_files(env: &dyn Fn(&str) -> Option<OsString>, windows: bool) -> Vec<PathBuf> {
    let first = |files: Vec<PathBuf>| {
        files.into_iter().find(|file| file.is_file()).and_then(|f| std::path::absolute(f).ok())
    };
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
pub(super) fn report(rc: &ProjectRc, diagnostics: &mut Vec<Diagnostic>) {
    let notice = match rc {
        ProjectRc::Absent | ProjectRc::Run(_) => return,
        ProjectRc::LeftOut(refused) => {
            let (level, ask) =
                if refused.unanswered { ("warning", "true") } else { ("info", "false") };
            let message = format!(
                "The project's {} did not run, because it can run any program on this computer.",
                refused.file
            );
            let params = [("file", refused.file), ("version", &refused.version), ("ask", ask)];
            advice(level, "latexmkrc-not-run", &params, message)
        }
        ProjectRc::Uncopied { file, error } => {
            let message = format!(
                "The project's {file} did not run: Lattice could not make the copy latexmk reads. {error}"
            );
            let params = [("file", *file), ("error", error)];
            advice("warning", "latexmkrc-not-copied", &params, message)
        }
    };
    diagnostics.insert(0, notice);
}

#[cfg(test)]
pub(crate) mod tests;
