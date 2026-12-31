//! The one place Lattice starts TeX, and the tools a TeX run starts.
//!
//! A [`TexRun`] can only be made by a constructor here. Each refuses a folder
//! holding a program named like a TeX tool (`project_programs`) and sets what
//! the run may execute; the run then starts under one of the methods that can
//! stop it, each of which looks at those folders again. For what a source
//! scan can tell, `scripts/check-tex-launch.mjs` fails CI for TeX started
//! elsewhere.

use super::aux_files::{self, AuxFiles};
use super::build::{abort, run_tracked, ActiveBuild};
use super::build_steps::BuildSteps;
use super::changes::{ChangesExports, Limits, Ran};
use super::engine_args::{set_engine, RESTRICTED_SHELL};
use super::{project_programs, search_paths};
use crate::commands;
use crate::models::ProjectManifest;
use crate::project;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// How often a run with a time limit is checked on.
const POLL: Duration = Duration::from_millis(100);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Engine {
    Pdf,
    Xe,
    Lua,
}

impl Engine {
    /// The engine a manifest's `engine` names; pdfLaTeX for any other word.
    pub(super) fn named(engine: &str) -> Self {
        match engine.trim().to_ascii_lowercase().as_str() {
            "xelatex" => Self::Xe,
            "lualatex" => Self::Lua,
            _ => Self::Pdf,
        }
    }

    pub(super) fn program(self) -> &'static str {
        match self {
            Self::Pdf => "pdflatex",
            Self::Xe => "xelatex",
            Self::Lua => "lualatex",
        }
    }
}

/// What a document an engine typesets directly may run. There is no full
/// shell escape here: only a latexmk build of a trusted project has it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Shell {
    Off,
    Restricted,
}

/// What a latexmk run is for, which decides what its documents may run.
#[derive(Debug, Clone, Copy)]
pub(super) enum Latexmk<'a> {
    /// The project's engine, with the shell escape the writer's trust allows.
    Project(&'a ProjectManifest),
    /// The named engine with shell escape off.
    NoShell(&'a str),
    /// `latexmk -c`, which typesets nothing.
    Clean,
}

/// An EPS converter restricted TeX may ask for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Converter {
    Repstopdf,
    Epstopdf,
}

impl Converter {
    pub(super) fn named(program: &str) -> Self {
        if program == "epstopdf" {
            Self::Epstopdf
        } else {
            Self::Repstopdf
        }
    }
}

/// How a run with a time limit ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Ended {
    Finished,
    /// Stopped by the writer, a newer request or the stall watchdog.
    Stopped,
    TimedOut,
}

pub(super) struct TexRun {
    command: Command,
    /// Each folder and document the check passed, looked at again at launch:
    /// other steps may run, and files arrive, after the run is made.
    checked: Vec<(PathBuf, String)>,
}

impl TexRun {
    /// `command`, run in `folder`, where `document` (relative to it) is what
    /// it typesets; `""` when it reads no document of the folder's own.
    fn checked(folder: &Path, document: &str, mut command: Command) -> Result<Self, String> {
        project_programs::check(folder, document)?;
        command.current_dir(folder);
        Ok(Self { command, checked: vec![(folder.to_path_buf(), document.to_string())] })
    }

    fn check_again(&self) -> Result<(), String> {
        for (folder, document) in &self.checked {
            project_programs::check(folder, document)?;
        }
        Ok(())
    }

    /// latexmk in `root`, typesetting in `document`'s own folder, with the
    /// intermediate files where `layout` puts them.
    pub(super) fn latexmk(
        root: &Path, layout: AuxFiles, document: &str, run: Latexmk,
    ) -> Result<Self, String> {
        let mut command = latexmk_into(root, layout, document);
        match run {
            Latexmk::Project(manifest) => {
                set_engine(&mut command, root, manifest);
            }
            Latexmk::NoShell(engine) => {
                command.args([project::latexmk_engine_arg(engine), "-no-shell-escape"]);
            }
            Latexmk::Clean => {
                command.stdin(Stdio::null());
            }
        }
        Self::checked(root, document, command)
    }

    /// latexmk typesetting in `root` itself, with shell escape off and none
    /// of [`Self::latexmk`]'s options: a graded build's command is its own.
    pub(super) fn pinned_latexmk(
        root: &Path, document: &str, engine: &str,
    ) -> Result<Self, String> {
        let mut command = latexmk_program();
        unwrapped_log(&mut command).args([project::latexmk_engine_arg(engine), "-no-shell-escape"]);
        Self::checked(root, document, command)
    }

    /// One engine run in `root`.
    pub(super) fn engine(
        engine: Engine, root: &Path, document: &str, shell: Shell,
    ) -> Result<Self, String> {
        let mut command = commands::command(engine.program());
        unwrapped_log(&mut command).arg(match shell {
            Shell::Off => "-no-shell-escape",
            Shell::Restricted => RESTRICTED_SHELL,
        });
        Self::checked(root, document, command)
    }

    /// Run in `folder` rather than where it was made: the folder the
    /// document's path resolves to, which a link may put elsewhere.
    pub(super) fn in_folder(self, folder: &Path) -> Result<Self, String> {
        let mut run = Self::checked(folder, "", self.command)?;
        run.checked.extend(self.checked);
        Ok(run)
    }

    pub(super) fn bibtex(root: &Path, document: &str) -> Result<Self, String> {
        Self::checked(root, document, commands::command("bibtex"))
    }

    /// A converter writing under `folder`, held to it (`openout_any=p`).
    pub(super) fn converter(converter: Converter, folder: &Path) -> Result<Self, String> {
        let mut command = match converter {
            Converter::Repstopdf => commands::command("repstopdf"),
            Converter::Epstopdf => {
                let mut command = commands::command("epstopdf");
                command.arg("--restricted");
                command
            }
        };
        command.env("openout_any", "p");
        Self::checked(folder, "", command)
    }

    /// The latexdiff at `program`, which starts kpsewhich by name from `newer`.
    pub(super) fn latexdiff(program: &Path, newer: &Path, document: &str) -> Result<Self, String> {
        let command = commands::with_child_path(Command::new(program));
        Self::checked(newer, document, command)
    }

    pub(super) fn arg(&mut self, arg: impl AsRef<std::ffi::OsStr>) -> &mut Self {
        self.command.arg(arg);
        self
    }

    pub(super) fn args(
        &mut self, args: impl IntoIterator<Item = impl AsRef<std::ffi::OsStr>>,
    ) -> &mut Self {
        self.command.args(args);
        self
    }

    pub(super) fn env(&mut self, name: &str, value: impl AsRef<std::ffi::OsStr>) -> &mut Self {
        self.command.env(name, value);
        self
    }

    pub(super) fn env_remove(&mut self, name: &str) -> &mut Self {
        self.command.env_remove(name);
        self
    }

    /// Let TeX find files named from the project folder (`search_paths`).
    pub(super) fn search_project_folder(&mut self, document: &str) -> &mut Self {
        search_paths::search_project_folder(&mut self.command, document);
        self
    }

    /// Run as `active`'s build: `active` stops it, and so does the stall
    /// watchdog. Answers the output and whether it was stopped.
    pub(super) fn tracked(
        self, active: &ActiveBuild, steps: &BuildSteps, start_error: &str, wait_error: &str,
    ) -> Result<(Output, bool), String> {
        self.check_again()?;
        run_tracked(self.command, active, steps, start_error, wait_error)
    }

    /// [`Self::tracked`], also stopped at `deadline` and once `wanted` says
    /// nobody waits for the result.
    pub(super) fn bounded(
        self, active: &ActiveBuild, steps: &BuildSteps, deadline: Instant,
        wanted: &(dyn Fn() -> bool + Sync), start_error: &str, wait_error: &str,
    ) -> Result<(Output, Ended), String> {
        self.check_again()?;
        let (done, finished) = mpsc::channel::<()>();
        let (ran, timed_out) = std::thread::scope(|scope| {
            // It keeps looking until the run ends, so a stop that landed
            // before the process started still stops it: `abort` only reaches
            // a registered build. Dropping `done` releases it.
            let watchdog = scope.spawn(move || {
                let mut timed_out = false;
                loop {
                    let left = deadline.saturating_duration_since(Instant::now());
                    let wait = if timed_out { POLL } else { left.min(POLL) };
                    if finished.recv_timeout(wait) != Err(mpsc::RecvTimeoutError::Timeout) {
                        return timed_out;
                    }
                    timed_out |= Instant::now() >= deadline;
                    if timed_out || !wanted() {
                        let _ = abort(active);
                    }
                }
            });
            let ran = run_tracked(self.command, active, steps, start_error, wait_error);
            drop(done);
            (ran, watchdog.join().unwrap_or(false))
        });
        let (output, stopped) = ran?;
        let ended = match (stopped, timed_out) {
            (false, _) => Ended::Finished,
            (true, true) => Ended::TimedOut,
            (true, false) => Ended::Stopped,
        };
        Ok((output, ended))
    }

    /// Run as `export`'s child, which its cancel and `limits` stop. The outer
    /// error is a refusal, the inner one a child that could not run.
    pub(super) fn exported(
        self, exports: &ChangesExports, export: u64, limits: Limits, capture: &Path, name: &str,
    ) -> Result<std::io::Result<Ran>, String> {
        self.check_again()?;
        Ok(exports.run(export, self.command, limits, capture, name))
    }

    /// The command itself, for a test of what a run is given.
    #[cfg(test)]
    pub(super) fn into_command(self) -> Command {
        self.command
    }
}

/// latexmk for a root document named relative to `root`, which holds the
/// project's rc file. `-cd` typesets in the document's own folder, as
/// TeXShop and LaTeX Workshop do: its `\input`s resolve from there, and its
/// PDF lands beside it, with the SyncTeX map, .aux and .log unless the hidden
/// build folder takes those (`aux_files`). Overleaf typesets in the project
/// folder instead, so a build also searches that (`search_paths`). From
/// `root` instead, a document in a subfolder left its fresh PDF at the top
/// while the preview showed whatever stale one sat beside it. latexmk still
/// reads `root`'s rc file before it changes folder.
///
/// That rc file, and the user's own `~/.latexmkrc`, may move the output or
/// start a previewer, which nothing here can follow: `$out_dir`/`$aux_dir`
/// built the PDF into a subfolder while the preview kept the stale one beside
/// the document, and `$preview_continuous_mode` kept latexmk watching for
/// edits so the build never ended. Command-line options outrank every rc
/// file, so `LATEXMK_OVERRIDES` pin those back and leave the rc's other rules
/// (engines, custom dependencies) in force.
///
/// The hidden folder is named by its full path: `-cd` changes folder before
/// latexmk reads the option. latexmk hands TeX `-output-directory` and moves
/// the PDF and SyncTeX map out beside the document after each pass that wrote
/// them.
fn latexmk_into(root: &Path, layout: AuxFiles, document: &str) -> Command {
    let mut command = latexmk_program();
    command.current_dir(root).arg("-cd").args(LATEXMK_OVERRIDES);
    if layout == AuxFiles::Hidden {
        let folder = aux_files::folder(root, document, layout);
        #[cfg(windows)]
        let folder = PathBuf::from(crate::host_paths::tex_path(&folder));
        // After `-auxdir=.` in the overrides: the last one wins.
        command.arg(format!("-auxdir={}", folder.display()));
        // TeX Live's engines have no -aux-directory (MiKTeX's do). latexmk
        // 4.76, Ubuntu 22.04's, passes it anyway: that first run fails and
        // leaves its .aux beside the document, and only then does latexmk
        // switch to emulating the folder. Newer ones emulate from the start
        // on their own. Set as a variable, not -emulate-aux-dir, which
        // latexmk 4.67 (Ubuntu 20.04's) rejects as a bad option; that one
        // ignores the variable.
        #[cfg(not(windows))]
        command.args(["-e", "$emulate_aux = 1;"]);
    }
    unwrapped_log(&mut command);
    command
}

/// Output beside the document (relative to it, after `-cd`), no previewer,
/// no watching for changes. See `latexmk_into`.
const LATEXMK_OVERRIDES: [&str; 4] = ["-outdir=.", "-auxdir=.", "-pv-", "-pvc-"];

fn latexmk_program() -> Command {
    let mut command = commands::command("latexmk");
    // latexmk 4.90 on Windows makes `-outdir=.` a full path by default and
    // hands it to TeX, which then names the document `D:/…/main.tex` in its
    // errors, where no diagnostic is read from, and hashes the folder into the
    // PDF's `/ID`.
    if cfg!(windows) {
        command.args(["-e", "$normalize_names=0;"]);
    }
    command
}

/// TeX breaks its terminal output and log at `max_print_line`, 79 characters
/// by default, mid-path and mid-message: a long file name reached the
/// diagnostics cut short (`e_here/deep.tex`, which cannot be opened), and so
/// did the message. Every run whose output is read is told never to wrap.
fn unwrapped_log(command: &mut Command) -> &mut Command {
    command.env("max_print_line", "10000")
}

/// latexmk as a build starts it, without the check: what tests compare a
/// refusal against.
#[cfg(test)]
pub(super) fn unchecked_latexmk(root: &Path) -> Command {
    latexmk_into(root, AuxFiles::Beside, "")
}

#[cfg(test)]
pub(super) fn unchecked_latexmk_into(root: &Path, layout: AuxFiles, document: &str) -> Command {
    latexmk_into(root, layout, document)
}

#[cfg(test)]
mod tests;
