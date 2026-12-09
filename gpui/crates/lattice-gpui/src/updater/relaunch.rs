//! Reopen the app once this process has exited, and leave evidence of how
//! that went.
//!
//! `cx.restart()` runs `open` in a detached script whose stderr is
//! `/dev/null` for an app started from Finder or the Dock, and never checks
//! that a new instance came up. Updates were seen to end with no new
//! instance and nothing in the log to say why. This script waits for the
//! old process to be gone, runs `open` and records its exit code and
//! stderr in `relaunch.log` beside the app's log, retries when `open` fails
//! or no instance of the executable appears, and as a last resort runs the
//! executable itself.

use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

/// Arguments: old pid, opener, app bundle, executable, log file.
const SCRIPT: &str = r#"
pid="$1"; opener="$2"; app="$3"; exe="$4"; log="$5"
note() { printf '%s relaunch: %s\n' "$(date '+%Y-%m-%dT%H:%M:%S%z')" "$*" >> "$log" 2>/dev/null; }
while kill -0 "$pid" 2>/dev/null; do sleep 0.1; done
attempt=1
while [ "$attempt" -le 3 ]; do
    err=$("$opener" "$app" 2>&1)
    code=$?
    note "open attempt $attempt of $app exited $code${err:+: $err}"
    if [ "$code" -eq 0 ]; then
        for _ in $(seq 1 30); do
            if pgrep -f "^$exe" >/dev/null 2>&1; then
                note "new instance is running"
                exit 0
            fi
            sleep 0.2
        done
        note "no new instance 6 s after open"
    fi
    attempt=$((attempt + 1))
    sleep 1
done
note "launching $exe directly"
nohup "$exe" >/dev/null 2>&1 &
"#;

/// The log of relaunches, in the folder the app's log is written in.
pub fn log_file(log_folder: Option<PathBuf>) -> PathBuf {
    log_folder
        .unwrap_or_else(std::env::temp_dir)
        .join("relaunch.log")
}

/// Start the script that reopens `app` after this process exits; the
/// caller then quits.
pub fn spawn(app: &Path, log: &Path) -> std::io::Result<()> {
    spawn_with(
        std::process::id(),
        Path::new("/usr/bin/open"),
        app,
        &std::env::current_exe()?,
        log,
    )
}

fn spawn_with(pid: u32, opener: &Path, app: &Path, exe: &Path, log: &Path) -> std::io::Result<()> {
    use std::os::unix::process::CommandExt as _;
    if let Some(folder) = log.parent() {
        std::fs::create_dir_all(folder).ok();
    }
    #[allow(
        clippy::disallowed_methods,
        reason = "restarting ourselves, so std's command is fine"
    )]
    Command::new("/bin/bash")
        .arg("-c")
        .arg(SCRIPT)
        .arg("relaunch")
        .arg(pid.to_string())
        .arg(opener)
        .arg(app)
        .arg(exe)
        .arg(log)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        // Its own group, so the old process's exit does not take it along.
        .process_group(0)
        .spawn()
        .map(drop)
}

#[cfg(all(test, unix))]
mod tests {
    use std::{os::unix::fs::PermissionsExt as _, time::Duration};

    use super::*;

    fn script(path: &Path, body: &str) {
        std::fs::write(path, format!("#!/bin/bash\n{body}\n")).unwrap();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// An `open` that fails every time, as the field failures looked to
    /// the app: the log must keep its exit code and stderr, and the new
    /// bundle's executable must still be started.
    #[test]
    fn a_failing_open_is_logged_with_its_exit_code_and_stderr_then_the_executable_is_run() {
        let dir = tempfile::tempdir().unwrap();
        let (opener, exe, started, log) = (
            dir.path().join("open"),
            dir.path().join("Lattice"),
            dir.path().join("started"),
            dir.path().join("logs").join("relaunch.log"),
        );
        script(&opener, "echo 'LSOpenURLsWithRole() failed' >&2; exit 7");
        script(&exe, &format!("touch '{}'", started.display()));
        // A process that has already exited stands in for the old app.
        let mut gone = Command::new("true").spawn().unwrap();
        gone.wait().unwrap();
        spawn_with(gone.id(), &opener, dir.path(), &exe, &log).unwrap();
        for _ in 0..200 {
            if started.exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let text = std::fs::read_to_string(&log).unwrap();
        assert!(started.exists(), "the executable was not run:\n{text}");
        assert!(
            text.contains("open attempt 3 of")
                && text.contains("exited 7: LSOpenURLsWithRole() failed")
                && text.contains("launching"),
            "{text}"
        );
    }
}
