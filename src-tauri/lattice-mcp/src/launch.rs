//! Starting Lattice for an `open_project` call that finds it not running:
//! the order of the checks, apart from the system calls that answer them
//! (`bridge_launch.rs`). The bridge includes this file by path.

use std::time::Duration;

use crate::session::SessionFile;

/// How long a started Lattice has to write its session file.
pub const DEADLINE: Duration = Duration::from_secs(20);

/// How long after `open` returns the app's process has to show.
const APPEARS: Duration = Duration::from_secs(5);

pub const SWITCH_OFF: &str = "Lattice's MCP host is off, so it was not started. Ask the user to turn it on in Settings › Agent › MCP (设置 › AI 助手 › MCP), then call again.";

pub const NO_ANSWER: &str = "Lattice was started but its MCP host did not answer in time. Ask the user to open Lattice and check Settings › Agent › MCP, then call again.";

pub const NOT_ANSWERING: &str = "Lattice is running but its MCP host did not answer in time. Ask the user to check that Lattice is responding and that Settings › Agent › MCP is on, then call again.";

pub const QUIT: &str = "Lattice was started and quit before its MCP host answered. Ask the user to open Lattice and check that it starts, then call again.";

/// This account's temporary folder under `/var/folders`, as the system gives
/// it rather than as `TMPDIR` says.
#[cfg(target_os = "macos")]
pub fn user_temp() -> Option<std::path::PathBuf> {
    use std::os::unix::ffi::OsStringExt as _;
    let mut path = vec![0_u8; 1024];
    // SAFETY: the buffer is as long as the length passed.
    let length = unsafe {
        libc::confstr(libc::_CS_DARWIN_USER_TEMP_DIR, path.as_mut_ptr().cast(), path.len())
    };
    // The length counts the closing NUL.
    if length == 0 || length > path.len() {
        return None;
    }
    path.truncate(length - 1);
    Some(std::ffi::OsString::from_vec(path).into())
}

/// What the system says and does for [`start`].
pub trait System {
    /// The running host's session, when there is one.
    fn session(&mut self) -> Option<SessionFile>;
    /// Whether Settings' MCP switch is on.
    fn switch_on(&mut self) -> bool;
    /// Whether the app's process is running.
    fn app_running(&mut self) -> bool;
    /// Start the app in the background.
    fn launch(&mut self) -> Result<(), String>;
    /// Since the call arrived.
    fn elapsed(&self) -> Duration;
    fn pause(&mut self);
}

/// The session to send the call to, starting Lattice when it is not running;
/// the error is the call's answer. Returns within [`DEADLINE`] and one pause
/// of what `system` itself takes.
pub fn start(system: &mut impl System) -> Result<SessionFile, String> {
    if let Some(session) = system.session() {
        return Ok(session);
    }
    if !system.switch_on() {
        return Err(SWITCH_OFF.to_string());
    }
    // `open` on a running app is a click on its Dock icon, which would bring
    // back the last project, so a running app is only waited for.
    let mut launched = None;
    if !system.app_running() {
        system.launch()?;
        launched = Some(system.elapsed());
    }
    let mut seen = false;
    loop {
        if let Some(session) = system.session() {
            return Ok(session);
        }
        let running = system.app_running();
        match launched {
            // It was quitting when the call arrived.
            None if !running => {
                // The writer may have turned it off and quit meanwhile.
                if !system.switch_on() {
                    return Err(SWITCH_OFF.to_string());
                }
                system.launch()?;
                launched = Some(system.elapsed());
            }
            None => {}
            Some(at) => {
                seen |= running;
                if !running && (seen || system.elapsed() >= at + APPEARS) {
                    return Err(QUIT.to_string());
                }
            }
        }
        if system.elapsed() >= DEADLINE {
            let why = if launched.is_some() { NO_ANSWER } else { NOT_ANSWERING };
            return Err(why.to_string());
        }
        system.pause();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STEP: Duration = Duration::from_millis(500);

    /// A system whose app, once started or already running, shows its process
    /// from step `appears`, writes its session at step `ready` and exits at
    /// step `exits`. One already running that exits can be started again.
    #[derive(Clone, Copy, Debug)]
    struct Fake {
        on: bool,
        already: bool,
        fails: bool,
        appears: Option<u32>,
        ready: Option<u32>,
        exits: Option<u32>,
        /// The step the writer turns the switch off at.
        off_at: Option<u32>,
        step: u32,
        launches: u32,
    }

    impl Fake {
        fn alive(&self) -> bool {
            let exited = self.exits.is_some_and(|exits| self.step >= exits);
            if self.already && !exited {
                return true;
            }
            self.launches > 0
                && self.appears.is_some_and(|at| self.step >= at)
                && (self.already || !exited)
        }
    }

    impl System for Fake {
        fn session(&mut self) -> Option<SessionFile> {
            let ready = self.alive() && self.ready.is_some_and(|at| self.step >= at);
            ready.then(|| SessionFile { socket: "s".into(), token: "t".into(), pid: 1 })
        }

        fn switch_on(&mut self) -> bool {
            self.on && self.off_at.is_none_or(|at| self.step < at)
        }

        fn app_running(&mut self) -> bool {
            self.alive()
        }

        fn launch(&mut self) -> Result<(), String> {
            assert!(!self.alive(), "started an app that was running: {self:?}");
            assert!(self.switch_on(), "started with the switch off: {self:?}");
            self.launches += 1;
            if self.fails { Err("no login".to_string()) } else { Ok(()) }
        }

        fn elapsed(&self) -> Duration {
            STEP * self.step
        }

        fn pause(&mut self) {
            self.step += 1;
            assert!(self.elapsed() <= DEADLINE + STEP, "waited past the deadline: {self:?}");
        }
    }

    /// The captain's and the plan's rules: with the switch off no call starts
    /// Lattice, and starting it returns in time, a failed or hung start
    /// included. Every combination of these states.
    #[test]
    fn every_state_answers_in_time_and_a_switch_that_is_off_starts_nothing() {
        let times = [None, Some(0), Some(1), Some(9), Some(12), Some(39), Some(40), Some(60)];
        for on in [false, true] {
            for already in [false, true] {
                for fails in [false, true] {
                    for appears in times {
                        for ready in times {
                            for exits in times {
                                for off_at in [None, Some(1), Some(12)] {
                                    let mut fake = Fake {
                                        on,
                                        already,
                                        fails,
                                        appears,
                                        ready,
                                        exits,
                                        off_at,
                                        step: 0,
                                        launches: 0,
                                    };
                                    let before = fake;
                                    let answer = start(&mut fake);
                                    assert!(fake.launches <= 1, "{before:?}");
                                    if !on || (already && exits.is_none()) {
                                        assert_eq!(fake.launches, 0, "{before:?}");
                                    }
                                    if answer.is_ok() {
                                        assert!(fake.session().is_some(), "{before:?}");
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    fn cold() -> Fake {
        Fake {
            on: true,
            already: false,
            fails: false,
            appears: Some(1),
            ready: Some(4),
            exits: None,
            off_at: None,
            step: 0,
            launches: 0,
        }
    }

    #[test]
    fn each_way_a_start_ends_says_which_it_was() {
        assert!(start(&mut cold()).is_ok());
        assert_eq!(start(&mut Fake { on: false, ..cold() }), Err(SWITCH_OFF.to_string()));
        assert_eq!(start(&mut Fake { fails: true, ..cold() }), Err("no login".to_string()));
        assert_eq!(start(&mut Fake { ready: None, ..cold() }), Err(NO_ANSWER.to_string()));
        assert_eq!(start(&mut Fake { exits: Some(2), ..cold() }), Err(QUIT.to_string()));
        assert_eq!(start(&mut Fake { appears: None, ..cold() }), Err(QUIT.to_string()));
        let running = Fake { already: true, ..cold() };
        assert_eq!(start(&mut Fake { ready: None, ..running }), Err(NOT_ANSWERING.to_string()));
        let mut quitting = Fake { exits: Some(2), appears: Some(3), ..running };
        assert!(start(&mut quitting).is_ok());
        assert_eq!(quitting.launches, 1);
        let mut turned_off = Fake { off_at: Some(1), ..quitting };
        (turned_off.step, turned_off.launches) = (0, 0);
        assert_eq!(start(&mut turned_off), Err(SWITCH_OFF.to_string()));
        assert_eq!(turned_off.launches, 0);
    }
}
