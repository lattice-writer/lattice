//! TexLab runs a project's latexmkrc on its own: for a document in a folder
//! with one, or below such a folder, it runs latexmk there to learn where the
//! output goes (`latexmk -dir-report`), with a copy of the rc file. That is
//! the project's Perl on opening a `.tex` file, so TexLab's latexmk gets a
//! system rc file that turns the others off. `$LATEXMKRCSYS` is how latexmk
//! is handed one, and TeX Live's launcher on Windows keeps it.

use crate::commands;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, PoisonError};
use std::time::SystemTime;

const BLOCKER: &str = "$auto_rc_use = 0;\n";

/// Point `command`'s children at the blocking rc file, once the latexmk they
/// would run is seen to obey it. An error means TexLab must not start.
pub(super) fn apply(command: &mut Command) -> Result<(), String> {
    static HELD: Mutex<Option<Tool>> = Mutex::new(None);
    let blocker = write_blocker()?;
    // With no latexmk, TexLab has none to run a project's rc with.
    if commands::available("latexmk") {
        let tool = tool();
        let mut held = HELD.lock().unwrap_or_else(PoisonError::into_inner);
        if tool.is_none() || *held != tool {
            holds(&blocker)?;
            *held = tool;
        }
    }
    command.env("LATEXMKRCSYS", blocker);
    Ok(())
}

/// What tells one installed latexmk from another, such as after an update.
type Tool = (PathBuf, u64, Option<SystemTime>);

fn tool() -> Option<Tool> {
    let file = fs::canonicalize(commands::resolve("latexmk")).ok()?;
    let metadata = fs::metadata(&file).ok()?;
    Some((file, metadata.len(), metadata.modified().ok()))
}

fn folder() -> Option<PathBuf> {
    #[cfg(test)]
    return Some(std::env::temp_dir().join(format!("lattice-test-texlab-{}", std::process::id())));
    #[cfg(not(test))]
    commands::app_support_dir()
}

fn write_blocker() -> Result<PathBuf, String> {
    let failed = |error: std::io::Error| {
        format!("TexLab is not started: could not write the file that keeps it from running a project's latexmkrc. {error}")
    };
    let folder = folder().ok_or("Lattice can't find its Application Support folder.")?;
    fs::create_dir_all(&folder).map_err(failed)?;
    let file = folder.join("texlab-latexmkrc");
    let temporary = file.with_file_name(crate::util::atomic_write_temporary(file.as_os_str()));
    fs::write(&temporary, BLOCKER).map_err(failed)?;
    fs::rename(&temporary, &file).map_err(failed)?;
    Ok(file)
}

/// Try it on an rc file that leaves a mark, since a latexmk too old to know
/// `$auto_rc_use` would run a project's. A probe that could not run confirms
/// nothing.
fn holds(blocker: &Path) -> Result<(), String> {
    const UNCONFIRMED: &str = "TexLab is not started: latexmk did not confirm that it keeps a project's latexmkrc from running. Check your TeX installation.";
    let folder = std::env::temp_dir().join(format!("lattice-rc-check-{}", uuid::Uuid::new_v4()));
    let ran = fs::create_dir_all(&folder)
        .and_then(|()| {
            fs::write(folder.join(".latexmkrc"), "open(my $mark, '>', 'ran'); close $mark;\n")
        })
        .and_then(|()| {
            // Not `commands::command`, whose `-norc` TexLab's latexmk lacks.
            commands::with_child_path(Command::new(commands::resolve("latexmk")))
                .current_dir(&folder)
                .env("LATEXMKRCSYS", blocker)
                .arg("--version")
                .stdin(Stdio::null())
                .output()
        })
        .is_ok_and(|output| output.status.success());
    let marked = folder.join("ran").exists();
    let _ = fs::remove_dir_all(&folder);
    if ran || !marked {
        Ok(())
    } else {
        Err(UNCONFIRMED.to_string())
    }
}

#[cfg(test)]
mod tests;
