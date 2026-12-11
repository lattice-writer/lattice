//! Running a code file in a terminal tab of its own: the tab is named for the
//! file and reused by the next run of it, the command is typed into the
//! tab's login shell once the shell shows its prompt (so conda, venv and
//! pyenv apply), and while the shell's foreground job is that run the tab
//! counts as running, which the build chip shows as Stop.

use std::{
    collections::BTreeSet,
    time::{Duration, Instant},
};

use gpui::{App, Context, Window};

use super::{SessionState, TerminalPanel, TerminalPanelEvent, stopping::running_command};

/// How long a typed command is assumed to be starting before the shell's
/// foreground job has to show it: a command that ends faster than this never
/// counts as having run.
const STARTING: Duration = Duration::from_millis(1500);
/// How long the shell may take to show its prompt before the command is typed
/// anyway.
const PROMPT_WAIT: Duration = Duration::from_secs(8);
/// How long the screen holds still before the shell counts as at its prompt.
const STILL: Duration = Duration::from_millis(250);
const POLL: Duration = Duration::from_millis(50);

/// What a run of a file has done since its command was typed.
#[derive(Clone, Copy, Debug)]
pub struct RunTrack {
    /// When the command was typed; `None` while the shell has not shown its
    /// prompt yet and the run is waiting to type it.
    typed: Option<Instant>,
    /// The shell's foreground job was something other than the shell.
    seen_busy: bool,
}

/// Why a file could not be run in its tab.
#[derive(Clone, Debug, PartialEq)]
pub enum RunRefused {
    /// The file's tab is still running something: its name.
    Busy(String),
    /// No project is open in the panel.
    NoProject,
}

impl TerminalPanel {
    /// The files whose runs are going now.
    pub fn running_files(&self, cx: &App) -> BTreeSet<String> {
        self.sessions
            .iter()
            .filter_map(|session| {
                Some((
                    session.file.as_ref()?,
                    session.run?,
                    session.screen.as_ref()?,
                ))
            })
            .filter(|(_, track, screen)| {
                let busy = running_command(screen.read(cx).terminal().read(cx)).is_some();
                busy || track
                    .typed
                    .is_none_or(|typed| !track.seen_busy && typed.elapsed() < STARTING)
            })
            .map(|(file, ..)| file.clone())
            .collect()
    }

    /// Run `relative` in its tab: reuse the tab if there is one that is
    /// free, else open one named for the file. `line` is what to type, given
    /// the folder the shell is in now (`None` while unknown), and ends in a
    /// Return.
    pub fn run_file(
        &mut self,
        relative: &str,
        line: impl Fn(Option<&std::path::Path>) -> String + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), RunRefused> {
        if self.root.is_none() {
            return Err(RunRefused::NoProject);
        }
        // A tab whose shell has ended cannot take a command: it keeps its
        // output as a plain tab and the run opens a fresh one.
        for session in &mut self.sessions {
            if session.file.as_deref() == Some(relative)
                && !matches!(
                    session.state,
                    SessionState::Starting | SessionState::Running
                )
            {
                session.file = None;
                session.run = None;
                session.run_wait = None;
            }
        }
        let existing = self
            .sessions
            .iter()
            .find(|session| session.file.as_deref() == Some(relative))
            .map(|session| session.key);
        let key = match existing {
            Some(key) => {
                if self.session_busy(key, cx) {
                    return Err(RunRefused::Busy(file_name(relative).to_string()));
                }
                self.bring_forward(key, true, window, cx);
                key
            }
            None => {
                self.start_terminal(true, window, cx);
                let Some(session) = self.sessions.last_mut() else {
                    return Err(RunRefused::NoProject);
                };
                session.file = Some(relative.to_string());
                session.name = Some(file_name(relative).to_string());
                session.key
            }
        };
        if let Some(session) = self.session_mut(key) {
            // Counts as running at once, so the chip reads Stop while the
            // shell is still starting up.
            session.run = Some(RunTrack {
                typed: None,
                seen_busy: false,
            });
        }
        self.watch_runs(window, cx);
        let waiting = cx.spawn_in(window, async move |panel, cx| {
            let started = Instant::now();
            let mut last: Option<String> = None;
            let mut still_since = Instant::now();
            loop {
                cx.background_executor().timer(POLL).await;
                let step = panel.update(cx, |panel, cx| panel.prompt_state(key, cx));
                let Ok(step) = step else { return };
                match step {
                    // The tab went away, or its shell ended: nothing will run.
                    None => {
                        panel
                            .update(cx, |panel, _| {
                                if let Some(session) = panel.session_mut(key) {
                                    session.run = None;
                                }
                            })
                            .ok();
                        return;
                    }
                    Some((idle, signature)) => {
                        if last.as_ref() != Some(&signature) {
                            last = Some(signature);
                            still_since = Instant::now();
                        }
                        let ready = idle && still_since.elapsed() >= STILL;
                        if ready || started.elapsed() > PROMPT_WAIT {
                            break;
                        }
                    }
                }
            }
            panel
                .update(cx, |panel, cx| {
                    // Stop may have cancelled the run while it waited.
                    let Some(session) = panel.session_mut(key) else {
                        return;
                    };
                    if !session.run.is_some_and(|track| track.typed.is_none()) {
                        return;
                    }
                    session.run = Some(RunTrack {
                        typed: Some(Instant::now()),
                        seen_busy: false,
                    });
                    panel.type_line(key, &line, cx);
                })
                .ok();
        });
        if let Some(session) = self.session_mut(key) {
            session.run_wait = Some(waiting);
        }
        Ok(())
    }

    /// Whether tab `key` has a run that is waiting for its prompt or just
    /// typed, or its shell is running something that is not its prompt.
    fn session_busy(&self, key: usize, cx: &App) -> bool {
        self.sessions
            .iter()
            .find(|session| session.key == key)
            .is_some_and(|session| {
                session.run.is_some()
                    || session.screen.as_ref().is_some_and(|screen| {
                        running_command(screen.read(cx).terminal().read(cx)).is_some()
                    })
            })
    }

    /// Whether tab `key`'s shell is at its prompt, and a signature of its
    /// screen that stops changing once the prompt is drawn; `None` when the
    /// tab is gone or its shell has ended.
    fn prompt_state(&self, key: usize, cx: &App) -> Option<(bool, String)> {
        let session = self.sessions.iter().find(|session| session.key == key)?;
        if !matches!(
            session.state,
            SessionState::Starting | SessionState::Running
        ) {
            return None;
        }
        let Some(screen) = session.screen.as_ref() else {
            return Some((false, String::new()));
        };
        let terminal = screen.read(cx).terminal().read(cx);
        let content = terminal.last_content();
        let drawn = !terminal.get_content().trim().is_empty();
        let signature = format!(
            "{:?}/{}/{}",
            content.cursor.point,
            content.total_lines,
            content.cells.len()
        );
        Some((drawn && running_command(terminal).is_none(), signature))
    }

    /// Type `line(shell's folder)` into tab `key`.
    fn type_line(
        &mut self,
        key: usize,
        line: &dyn Fn(Option<&std::path::Path>) -> String,
        cx: &mut Context<Self>,
    ) {
        let Some(screen) = self
            .sessions
            .iter()
            .find(|session| session.key == key)
            .and_then(|session| session.screen.clone())
        else {
            return;
        };
        let terminal = screen.read(cx).terminal().clone();
        terminal.update(cx, |terminal, _| {
            let folder = terminal.working_directory();
            let typed = line(folder.as_deref());
            terminal.input(typed.into_bytes());
        });
    }

    /// Send the interrupt to the foreground job of the tab running
    /// `relative`: SIGINT to its process group, as Ctrl-C does. False when
    /// no tab runs it.
    pub fn stop_run(&mut self, relative: &str, cx: &mut Context<Self>) -> bool {
        let Some(session) = self
            .sessions
            .iter_mut()
            .find(|session| session.file.as_deref() == Some(relative))
        else {
            return false;
        };
        // A run still waiting for its prompt has typed nothing: cancel it.
        if session.run.is_some_and(|track| track.typed.is_none()) {
            session.run = None;
            session.run_wait = None;
            return true;
        }
        let Some(screen) = session.screen.clone() else {
            return false;
        };
        screen
            .read(cx)
            .terminal()
            .clone()
            .update(cx, |terminal, _| {
                #[cfg(any(target_os = "macos", target_os = "linux"))]
                if let (Some(job), Some(shell)) = (terminal.pid(), terminal.pid_getter()) {
                    // The shell's own group is Return's to deal with: only a job
                    // it started is interrupted by signal; at the prompt, Ctrl-C
                    // clears the line, as it would by hand.
                    if job != shell.fallback_pid() {
                        // SAFETY: killpg on a process group id the terminal's
                        // foreground query returned; a group that has gone is an
                        // ESRCH error, ignored.
                        unsafe { libc::killpg(job.as_u32() as i32, libc::SIGINT) };
                        return;
                    }
                }
                terminal.input(lattice_core::run_file::INTERRUPT);
            });
        true
    }

    /// Keep `runs` current while any run is pending: a program that ends
    /// draws a prompt, but one that ends silently only shows in the shell's
    /// foreground job, so look every quarter second.
    fn watch_runs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.run_watch.is_some() {
            return;
        }
        self.run_watch = Some(cx.spawn_in(window, async move |panel, cx| {
            let mut last: Option<BTreeSet<String>> = None;
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(250))
                    .await;
                let Ok(going) = panel.update(cx, |panel, cx| {
                    panel.settle_runs(cx);
                    let running = panel.running_files(cx);
                    if last.as_ref() != Some(&running) {
                        last = Some(running.clone());
                        cx.emit(TerminalPanelEvent::RunsChanged(running));
                    }
                    let pending = panel.sessions.iter().any(|session| session.run.is_some());
                    if !pending {
                        panel.run_watch = None;
                    }
                    pending
                }) else {
                    return;
                };
                if !going {
                    return;
                }
            }
        }));
    }

    /// A run whose job has been seen and has ended, or never showed within
    /// [`STARTING`], is over.
    fn settle_runs(&mut self, cx: &App) {
        let busy: Vec<(usize, bool)> = self
            .sessions
            .iter()
            .map(|session| {
                let busy = session.screen.as_ref().is_some_and(|screen| {
                    running_command(screen.read(cx).terminal().read(cx)).is_some()
                });
                (session.key, busy)
            })
            .collect();
        for session in &mut self.sessions {
            let Some(mut track) = session.run else {
                continue;
            };
            let Some(typed) = track.typed else { continue };
            let busy = busy.iter().any(|(key, busy)| *key == session.key && *busy);
            if busy {
                track.seen_busy = true;
                session.run = Some(track);
            } else if track.seen_busy || typed.elapsed() >= STARTING {
                session.run = None;
            }
        }
    }
}

fn file_name(relative: &str) -> &str {
    relative.rsplit('/').next().unwrap_or(relative)
}
