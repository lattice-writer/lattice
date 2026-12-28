//! The Mac's side of starting Lattice for `open_project` (`launch.rs`): the
//! app the bridge is part of, its MCP switch, and `open`. The bridge includes
//! this file by path.
//!
//! Only a bridge inside a Lattice app starts it; on other systems, and from a
//! build tree, the call is answered as every other is while Lattice is away.

use serde_json::Value;

use crate::session::SessionFile;

/// Appended to the "isn't running" answer where this bridge can start
/// Lattice.
#[cfg(target_os = "macos")]
const HINT: &str = " To start it in the background and open a project, call open_project.";

/// Whether `message` is the one call that starts Lattice.
pub fn starts(message: &Value) -> bool {
    message["method"] == "tools/call"
        && message["params"]["name"] == "open_project"
        && message.get("id").is_some()
}

/// Start the app and wait for its session, or `None` when this bridge cannot
/// start one, or a session was named for it.
pub fn start() -> Option<Result<SessionFile, String>> {
    if std::env::var_os(crate::session::ENV_SESSION).is_some() {
        return None;
    }
    #[cfg(target_os = "macos")]
    {
        mac::start()
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

/// `why`, with where to go next.
pub fn explain(why: &str) -> String {
    #[cfg(target_os = "macos")]
    if mac::app().is_some() {
        return format!("{why}{HINT}");
    }
    why.to_string()
}

#[cfg(target_os = "macos")]
mod mac {
    use std::{
        fs::File,
        io::Read as _,
        os::fd::AsRawFd as _,
        path::{Path, PathBuf},
        process::{Command, Stdio},
        time::{Duration, Instant},
    };

    use serde_json::Value;

    use crate::{
        launch::{self, DEADLINE, System},
        session::{self, SessionFile},
    };

    const PAUSE: Duration = Duration::from_millis(100);

    /// How long `open` itself may take.
    const OPEN: Duration = Duration::from_secs(10);

    pub struct App {
        bundle: PathBuf,
        executable: PathBuf,
        /// The app's data folder, holding its settings and session file.
        data: PathBuf,
    }

    /// The app this bridge is in. A registration runs it through a link, so
    /// the link is followed first.
    pub fn app() -> Option<App> {
        let bridge = std::env::current_exe().ok()?.canonicalize().ok()?;
        let macos = bridge.parent()?;
        let contents = macos.parent()?;
        let bundle = contents.parent()?;
        bundle.extension().filter(|extension| *extension == "app")?;
        let info = std::fs::read_to_string(contents.join("Info.plist")).ok()?;
        // `flavor.rs`'s folders, by the identifier it reads them by.
        let folder = match plist_string(&info, "CFBundleIdentifier")? {
            "app.leo1oel.researchwriter" => "app.leo1oel.lattice",
            "app.leo1oel.lattice-beta" => "lattice-gpui",
            _ => return None,
        };
        Some(App {
            executable: macos.join(plist_string(&info, "CFBundleExecutable")?),
            bundle: bundle.to_path_buf(),
            data: dirs::data_dir()?.join(folder),
        })
    }

    /// The string under `key` in an XML property list.
    fn plist_string<'a>(plist: &'a str, key: &str) -> Option<&'a str> {
        let after = plist.split_once(&format!("<key>{key}</key>"))?.1;
        let value = after.trim_start().strip_prefix("<string>")?;
        Some(value.split_once("</string>")?.0)
    }

    pub fn start() -> Option<Result<SessionFile, String>> {
        let app = app()?;
        let started = Instant::now();
        // One bridge starts the app at a time, held until its session is
        // there: a second `open` would reach the starting app as a click on
        // its Dock icon.
        let _lock = match lock(&app.data, started) {
            Ok(lock) => lock,
            Err(error) => return Some(Err(error)),
        };
        Some(launch::start(&mut Mac { app, started }))
    }

    fn lock(data: &Path, started: Instant) -> Result<File, String> {
        let folder = data.join("mcp");
        let file = std::fs::create_dir_all(&folder)
            .and_then(|()| File::create(folder.join("launch.lock")))
            .map_err(|error| format!("Lattice could not be started: {error}"))?;
        // SAFETY: the descriptor is the open file's.
        while unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            if started.elapsed() >= DEADLINE {
                return Err(launch::NO_ANSWER.to_string());
            }
            std::thread::sleep(PAUSE);
        }
        Ok(file)
    }

    struct Mac {
        app: App,
        started: Instant,
    }

    impl System for Mac {
        fn session(&mut self) -> Option<SessionFile> {
            session::find_in(std::slice::from_ref(&self.app.data)).ok()
        }

        fn switch_on(&mut self) -> bool {
            std::fs::read(self.app.data.join("settings.json"))
                .ok()
                .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
                .is_some_and(|settings| settings["mcpHost"] == true)
        }

        fn app_running(&mut self) -> bool {
            // `-x` without `-a`: this account's processes only, as another's
            // Lattice writes no session here.
            let Ok(list) = Command::new("/bin/ps").args(["-x", "-o", "comm="]).output() else {
                return false;
            };
            String::from_utf8_lossy(&list.stdout)
                .lines()
                .any(|line| Path::new(line.trim()) == self.app.executable)
        }

        fn launch(&mut self) -> Result<(), String> {
            let failed = |why: &str| {
                format!(
                    "Lattice could not be started: {why}. It needs a user logged in to this Mac's \
                     desktop."
                )
            };
            // `-g` leaves the app in front where it is. The app inherits
            // `open`'s environment, and this one is an agent's: its keys and
            // provider addresses must not become Lattice's.
            let mut open = Command::new("/usr/bin/open")
                .env_clear()
                .envs(
                    ["HOME", "USER", "LOGNAME", "SHELL"]
                        .iter()
                        .filter_map(|name| Some((name, std::env::var_os(name)?))),
                )
                .envs(launch::user_temp().map(|temp| ("TMPDIR", temp)))
                .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
                .args(["-g", "-a"])
                .arg(&self.app.bundle)
                .args(["--args", "--quiet-launch"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn()
                .map_err(|error| failed(&error.to_string()))?;
            let asked = Instant::now();
            loop {
                match open.try_wait() {
                    Ok(Some(status)) if status.success() => return Ok(()),
                    Ok(Some(status)) => {
                        let mut said = String::new();
                        if let Some(mut stderr) = open.stderr.take() {
                            let _ = stderr.read_to_string(&mut said);
                        }
                        let said = said.trim().trim_end_matches('.');
                        return Err(failed(&if said.is_empty() {
                            status.to_string()
                        } else {
                            said.to_string()
                        }));
                    }
                    Ok(None) if asked.elapsed() < OPEN => std::thread::sleep(PAUSE),
                    Ok(None) => {
                        let _ = open.kill();
                        let _ = open.wait();
                        return Err(failed("macOS did not answer"));
                    }
                    Err(error) => return Err(failed(&error.to_string())),
                }
            }
        }

        fn elapsed(&self) -> Duration {
            self.started.elapsed()
        }

        fn pause(&mut self) {
            std::thread::sleep(PAUSE);
        }
    }
}
