//! One `rtex serve` child per project, and the window it reports to.

use super::install::installed_executable;
use super::style_watch::StyleFiles;
use super::{bibliography_links, home, saved_layout};
use crate::commands::{spawn_in_new_process_group, with_child_path};
use crate::host::{Sink, StreamBody};
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

static NEXT_SESSION: AtomicU64 = AtomicU64::new(1);

/// The commands a window may send. `export_pdf` writes wherever it is told and
/// `quit` belongs to [`Session::stop`], so neither passes.
const ALLOWED_COMMANDS: [&str; 5] = ["edit", "set_document", "request_layout", "status", "spans"];

/// `line` as rtex should receive it, when it is one JSON object naming an
/// allowed command.
pub fn allowed_command(line: &str) -> Result<String, String> {
    let value: serde_json::Value = serde_json::from_str(line)
        .map_err(|error| format!("Not a live preview command: {error}"))?;
    let command = value.get("cmd").and_then(serde_json::Value::as_str).unwrap_or_default();
    if !value.is_object() || !ALLOWED_COMMANDS.contains(&command) {
        return Err(format!("Live preview does not accept the command {command:?}."));
    }
    // Re-serialized, so the line holds no raw newline that would split it.
    Ok(value.to_string())
}

/// rtex's build folder for `main` in `root`: outside the project, so neither
/// latexmk's artifacts, the file watcher nor an Overleaf sync ever sees it.
/// Another main document, or another project at the same path, gets a folder
/// of its own rather than the passes of the last one.
pub(super) fn build_dir(root: &Path, main: &Path) -> Option<PathBuf> {
    let key = crate::util::sha256_hex(root.join(main).to_string_lossy().as_bytes());
    home().map(|home| home.join("builds").join(&key[..16]).join(bibliography_links::NESTED))
}

/// A running `rtex serve` for one project.
pub struct Session {
    id: u64,
    /// Shared with the event thread, which reads how rtex ended once its
    /// output closes; taken by [`Session::stop`], so an exit Lattice asked
    /// for is not reported as one of rtex's own.
    child: Arc<Mutex<Option<Child>>>,
    stdin: Option<ChildStdin>,
    build_dir: PathBuf,
    style_watch: Option<Sender<()>>,
}

impl Session {
    /// Start rtex on `main_file` (relative to `root`). Every line it prints is
    /// sent to `events` as it arrives, and a final
    /// `{"event":"SessionExited",…}` when it stops on its own: the last lines
    /// of its stderr, and its exit `code` or the `signal` that ended it.
    /// `{"event":"StyleFilesChanged"}` says that a style or macro file rtex
    /// loaded changed: only a new session shows it.
    pub fn start(
        root: &Path, main_file: &str, events: Arc<dyn Sink<StreamBody>>,
    ) -> Result<Self, String> {
        let executable = installed_executable()
            .ok_or("The live preview engine is not installed. Turn live preview on again.")?;
        let main = safe_relative(main_file)
            .filter(|main| root.join(main).is_file())
            .ok_or_else(|| format!("The main file {main_file:?} is not in the project."))?;
        let build_dir =
            build_dir(root, &main).ok_or("Could not locate the live preview folder.")?;
        std::fs::create_dir_all(&build_dir)
            .map_err(|error| format!("Could not create the live preview folder: {error}"))?;
        let mut flags = discard_outdated(&build_dir, root);
        // A saved layout does not record a bibliography outside the project, so
        // it would show the citations as they were before that file changed.
        if bibliography_links::link(&build_dir, root, &main)
            && !flags.contains(&"--no-restore-layout")
        {
            flags.push("--no-restore-layout");
        }
        let styles = StyleFiles::new(root, &main);
        let id = NEXT_SESSION.fetch_add(1, Ordering::Relaxed);
        let mut command = serve_command(&executable, root, &main, &build_dir);
        command.args(flags);
        let mut child = spawn_in_new_process_group(&mut command)
            .map_err(|error| format!("Could not start the live preview engine: {error}"))?;
        let stdin = child.stdin.take();
        let stdout = child.stdout.take().ok_or("Could not read the live preview engine.")?;
        let stderr = child.stderr.take().ok_or("Could not read the live preview engine.")?;
        let tail = Arc::new(Mutex::new(StderrTail::default()));
        let tail_reader = Arc::clone(&tail);
        std::thread::spawn(move || read_stderr(stderr, &tail_reader));
        let child = Arc::new(Mutex::new(Some(child)));
        let watched = Arc::clone(&child);
        let changes = Arc::clone(&events);
        let style_watch = Some(styles.watch(move || {
            let changed = serde_json::json!({ "event": "StyleFilesChanged" });
            // A window that has gone has no preview to replace.
            let _ = changes.send(StreamBody::Json(changed.to_string()));
        }));
        std::thread::spawn(move || forward_events(stdout, &*events, id, &tail, &watched));
        log::info!(target: "lattice::live-preview", "Started rtex session {id} for {}", crate::host_paths::log_path(root));
        Ok(Self { id, child, stdin, build_dir, style_watch })
    }

    pub fn id(&self) -> u64 {
        self.id
    }

    pub fn build_dir(&self) -> &Path {
        &self.build_dir
    }

    /// Write one command line. Commands reach rtex in the order they are sent,
    /// which is what keeps a late edit from landing before an earlier one.
    pub fn send(&mut self, line: &str) -> Result<(), String> {
        let stdin = self.stdin.as_mut().ok_or("The live preview engine has stopped.")?;
        stdin
            .write_all(line.as_bytes())
            .and_then(|()| stdin.write_all(b"\n"))
            .and_then(|()| stdin.flush())
            .map_err(|_| "The live preview engine has stopped.".to_string())
    }

    /// Ask rtex to close its engines, and end the whole process group if it
    /// has not within a second. Returns at once; the wait runs on its own
    /// thread.
    pub fn stop(mut self) {
        if let Some(finish) = self.shutdown() {
            std::thread::spawn(finish);
        }
    }

    /// [`Session::stop`], returning only once the processes are gone: before
    /// the app exits or rtex's files are deleted.
    pub(crate) fn stop_and_wait(mut self) {
        if let Some(finish) = self.shutdown() {
            finish();
        }
    }

    /// [`Session::stop_and_wait`] through a shared handle: the GPUI app
    /// holds its session behind a mutex, and its reinstall deletes rtex only
    /// once the processes are gone.
    pub fn stop_now(&mut self) {
        if let Some(finish) = self.shutdown() {
            finish();
        }
    }

    fn shutdown(&mut self) -> Option<impl FnOnce() + Send + 'static> {
        self.style_watch = None;
        if let Some(mut stdin) = self.stdin.take() {
            let _ = stdin.write_all(b"{\"cmd\":\"quit\"}\n").and_then(|()| stdin.flush());
        }
        let mut child = self.child.lock().unwrap_or_else(PoisonError::into_inner).take()?;
        let id = self.id;
        Some(move || {
            let deadline = Instant::now() + Duration::from_secs(1);
            while Instant::now() < deadline {
                if matches!(child.try_wait(), Ok(Some(_))) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            // rtex's LuaLaTeX engines share its group: end them even when
            // rtex itself has already gone.
            crate::sidecar::terminate_process_group(&mut child);
            log::info!(target: "lattice::live-preview", "Stopped rtex session {id}");
        })
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if let Some(finish) = self.shutdown() {
            std::thread::spawn(finish);
        }
    }
}

/// Delete what an earlier session left in `build_dir` that rtex would draw
/// although the files behind it have changed. Returns the flags that keep rtex
/// from reading whatever could not be deleted.
fn discard_outdated(build_dir: &Path, root: &Path) -> Vec<&'static str> {
    // A cached picture is keyed on the preamble's and body's own text, not on
    // what a package or style file gives it, so after such a file changes rtex
    // draws the old picture on every pass. Within a session the cache stays,
    // because it is what keeps a picture-heavy document's passes short; such a
    // change starts a new session instead (`style_watch`).
    let pictures = match std::fs::remove_dir_all(build_dir.join("bg").join("pic-cache")) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    };
    [
        (saved_layout::discard_outdated(build_dir, root), "--no-restore-layout"),
        (pictures, "--no-picture-cache"),
    ]
    .into_iter()
    .filter_map(|(discarded, flag)| {
        let error = discarded.err()?;
        log::warn!(target: "lattice::live-preview", "Not using outdated files ({flag}): {error}");
        Some(flag)
    })
    .collect()
}

/// `rtex serve` on `main` in `root`, working in `build_dir`.
fn serve_command(executable: &Path, root: &Path, main: &Path, build_dir: &Path) -> Command {
    // The TeX locations a GUI launch would not inherit, so rtex finds the
    // user's own lualatex and kpsewhich.
    let mut command = with_child_path(Command::new(executable));
    command
        .arg("serve")
        .arg("--project")
        .arg(root)
        .arg("--main")
        .arg(main.to_string_lossy().as_ref())
        .arg("--build")
        .arg(build_dir)
        .current_dir(build_dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

/// `path` when it is relative and stays inside the folder it is joined to.
fn safe_relative(path: &str) -> Option<PathBuf> {
    let path = Path::new(path);
    (!path.as_os_str().is_empty()
        && path.components().all(|part| matches!(part, Component::Normal(_))))
    .then(|| path.to_path_buf())
}

/// The last lines rtex wrote to stderr, for the error the window shows when
/// it exits.
#[derive(Default)]
struct StderrTail(VecDeque<String>);

impl StderrTail {
    const LINES: usize = 20;

    fn push(&mut self, line: String) {
        if self.0.len() == Self::LINES {
            self.0.pop_front();
        }
        self.0.push_back(line);
    }

    fn text(&self) -> String {
        self.0.iter().cloned().collect::<Vec<_>>().join("\n")
    }
}

fn read_stderr(stderr: impl Read, tail: &Mutex<StderrTail>) {
    for line in BufReader::new(stderr).lines() {
        let Ok(line) = line else { break };
        log::debug!(target: "lattice::live-preview", "rtex: {line}");
        if let Ok(mut tail) = tail.lock() {
            tail.push(line);
        }
    }
}

/// Pass each stdout line to the window as JSON it parses itself. A window that
/// has gone (reloaded or closed) ends the forwarding; the session is stopped
/// by whoever owns it.
fn forward_events(
    stdout: ChildStdout, events: &dyn Sink<StreamBody>, id: u64, tail: &Mutex<StderrTail>,
    child: &Mutex<Option<Child>>,
) {
    #[cfg(unix)]
    let stdout = UntilExit { stdout, child };
    let mut reader = BufReader::new(stdout);
    let mut line = String::new();
    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        let trimmed = line.trim_end();
        // rtex prints one JSON object per line; anything else is not for the
        // window, and a malformed line must not break its parser.
        if !trimmed.starts_with('{')
            || serde_json::from_str::<serde::de::IgnoredAny>(trimmed).is_err()
        {
            log::debug!(target: "lattice::live-preview", "rtex printed: {trimmed}");
            continue;
        }
        if events.send(StreamBody::Json(trimmed.to_string())).is_err() {
            return;
        }
    }
    // Give stderr a moment to deliver the reason rtex stopped.
    std::thread::sleep(Duration::from_millis(100));
    let Some((code, signal)) = exit_status(child) else {
        // Stopped by its owner: nobody waits for word of it.
        return;
    };
    let stderr = tail.lock().map(|tail| tail.text()).unwrap_or_default();
    log::warn!(
        target: "lattice::live-preview",
        "rtex session {id} exited on its own (code {code:?}, signal {signal:?}): {stderr}"
    );
    let exited = serde_json::json!({
        "event": "SessionExited", "session": id, "stderr": stderr, "code": code, "signal": signal,
    });
    let _ = events.send(StreamBody::Json(exited.to_string()));
}

/// rtex's output, ending once rtex has exited and what it wrote has been read.
/// A child the app spawns elsewhere can inherit the pipe's write end before std
/// marks it close-on-exec, and no end of file comes while that child lives.
#[cfg(unix)]
struct UntilExit<'a> {
    stdout: ChildStdout,
    child: &'a Mutex<Option<Child>>,
}

#[cfg(unix)]
impl Read for UntilExit<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        use std::os::fd::AsRawFd as _;
        loop {
            // Looked at before the poll: output written before the exit is
            // then already there to be found.
            let exited = self
                .child
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .as_mut()
                .is_some_and(|child| matches!(child.try_wait(), Ok(Some(_))));
            let mut wanted =
                libc::pollfd { fd: self.stdout.as_raw_fd(), events: libc::POLLIN, revents: 0 };
            // SAFETY: one pollfd, alive for the call, on a pipe this owns.
            match unsafe { libc::poll(&mut wanted, 1, if exited { 0 } else { 100 }) } {
                0 if exited => return Ok(0),
                0 => {}
                1.. => return self.stdout.read(buffer),
                _ => return Err(std::io::Error::last_os_error()),
            }
        }
    }
}

/// How the child ended, as its exit code or the signal that ended it, waiting
/// up to a second for it to finish after closing its output. `None` when
/// [`Session::stop`] took it first.
fn exit_status(child: &Mutex<Option<Child>>) -> Option<(Option<i32>, Option<i32>)> {
    let deadline = Instant::now() + Duration::from_secs(1);
    loop {
        let mut slot = child.lock().unwrap_or_else(PoisonError::into_inner);
        let status = match slot.as_mut()?.try_wait() {
            Ok(Some(status)) => Some(status),
            Ok(None) if Instant::now() < deadline => None,
            // Still running with its output closed, or unreadable: report
            // the exit without a status.
            Ok(None) | Err(_) => return Some((None, None)),
        };
        if let Some(status) = status {
            #[cfg(unix)]
            let signal = std::os::unix::process::ExitStatusExt::signal(&status);
            #[cfg(not(unix))]
            let signal = None;
            return Some((status.code(), signal));
        }
        drop(slot);
        std::thread::sleep(Duration::from_millis(25));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_editing_and_status_commands_reach_rtex() {
        let edit = r#"{"cmd":"edit","path":"main.tex","start":3,"end":3,"text":"a\nb"}"#;
        let sent = allowed_command(edit).unwrap();
        assert!(!sent.contains('\n'), "{sent}");
        assert!(sent.contains(r#""text":"a\nb""#), "{sent}");
        for refused in [
            r#"{"cmd":"export_pdf","out":"/tmp/x.pdf"}"#,
            r#"{"cmd":"quit"}"#,
            r#"["edit"]"#,
            "not json",
        ] {
            assert!(allowed_command(refused).is_err(), "{refused}");
        }
    }

    /// Reopening must not show what a changed file made outdated: rtex 0.0.12
    /// keeps drawing a cached TikZ picture after the `.sty` styling it changed.
    #[test]
    fn a_start_drops_the_pictures_cached_by_an_earlier_session() {
        let root = crate::test_support::TempDir::new("live-preview-project");
        let build = crate::test_support::TempDir::new("live-preview-build");
        build.write("bg/pic-cache/index.json", "{}");
        build.write("bg/pass-0/main.aux", "\\relax");
        assert_eq!(discard_outdated(&build, &root), Vec::<&str>::new());
        assert!(!build.join("bg/pic-cache").exists());
        assert!(build.join("bg/pass-0/main.aux").exists());
    }

    #[test]
    fn main_files_must_stay_inside_the_project() {
        assert_eq!(safe_relative("main.tex"), Some(PathBuf::from("main.tex")));
        assert_eq!(safe_relative("paper/ms.tex"), Some(PathBuf::from("paper/ms.tex")));
        for refused in ["", "/etc/passwd", "../x.tex", "a/../../x.tex", "./main.tex"] {
            assert_eq!(safe_relative(refused), None, "{refused}");
        }
    }

    /// rtex's bibliographies once it settles on `main` in `project`: the
    /// `.bbl` of each background pass.
    fn rtex_bibliographies(project: &Path, main: &str) -> Vec<String> {
        let executable = PathBuf::from(std::env::var("LATTICE_RTEX").expect("LATTICE_RTEX"));
        let folder = crate::test_support::TempDir::new("live-preview-build");
        let build = folder.join(bibliography_links::NESTED);
        std::fs::create_dir_all(&build).unwrap();
        bibliography_links::link(&build, project, Path::new(main));
        let mut command = serve_command(&executable, project, Path::new(main), &build);
        let mut child = spawn_in_new_process_group(command.stderr(Stdio::null())).unwrap();
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(b"{\"cmd\":\"status\"}\n").unwrap();
        let stdout = child.stdout.take().unwrap();
        let (layouts, settled) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                let Ok(event) = serde_json::from_str::<serde_json::Value>(&line) else { continue };
                let state = event.pointer("/convergence/state").and_then(serde_json::Value::as_str);
                if matches!(state, Some("Converged" | "PassLimitReached")) {
                    let _ = layouts.send(());
                    return;
                }
            }
        });
        let finished = settled.recv_timeout(Duration::from_secs(120));
        crate::sidecar::terminate_process_group(&mut child);
        finished.expect("rtex laid the document out");
        let stem = Path::new(main).file_stem().unwrap().to_string_lossy().into_owned();
        std::fs::read_dir(build.join("bg"))
            .unwrap()
            .filter_map(|pass| {
                std::fs::read_to_string(pass.ok()?.path().join(format!("{stem}.bbl"))).ok()
            })
            .collect()
    }

    const KNUTH: &str =
        "@book{knuth, author={Donald Knuth}, title={The TeXbook}, publisher={AW}, year={1984}}\n";

    /// The reproduction of a project's own `.bst` that rtex's BibTeX never
    /// found: every citation `[?]` and no reference list in its layout, while
    /// the build's PDF had both.
    #[test]
    #[ignore = "requires rtex (set LATTICE_RTEX to its executable) and TeX Live"]
    fn rtex_typesets_a_bibliography_in_the_projects_own_style() {
        let project = crate::test_support::TempDir::new("live-preview-bst");
        let plain = Command::new("kpsewhich").arg("plain.bst").output().unwrap();
        let plain = String::from_utf8(plain.stdout).unwrap();
        project.write("local.bst", std::fs::read(plain.trim()).unwrap());
        project.write("refs.bib", KNUTH);
        project.write(
            "main.tex",
            "\\documentclass{article}\\begin{document}See \\cite{knuth}.\n\\bibliographystyle{local}\\bibliography{refs}\\end{document}\n",
        );
        let bibliographies = rtex_bibliographies(&project, "main.tex");
        assert!(
            bibliographies.iter().any(|bbl| bbl.contains("\\bibitem{knuth}")),
            "{bibliographies:?}"
        );
    }

    /// A main document in a subfolder, which latexmk typesets in its own
    /// folder (`-cd`): rtex 0.0.4 ran its BibTeX elsewhere, so
    /// `\bibliography{../../references}` missed and the layout had `[?]` for
    /// every citation and no reference list.
    #[test]
    #[ignore = "requires rtex (set LATTICE_RTEX to its executable) and TeX Live"]
    fn rtex_typesets_a_subfolder_document_from_its_own_folder() {
        let project = crate::test_support::TempDir::new("live-preview-subfolder");
        project.write("references.bib", KNUTH);
        project.write("cv/sop/body.tex", "See \\cite{knuth}.\n");
        project.write(
            "cv/sop/sop.tex",
            "\\documentclass{article}\\begin{document}\\input{body}\n\\bibliographystyle{plain}\\bibliography{../../references}\\end{document}\n",
        );
        let bibliographies = rtex_bibliographies(&project, "cv/sop/sop.tex");
        assert!(
            bibliographies.iter().any(|bbl| bbl.contains("\\bibitem{knuth}")),
            "{bibliographies:?}"
        );
    }

    /// `\bibliography{../refs}`, the file beside the project's folder: the
    /// preview showed `[?]` for every citation.
    #[test]
    #[ignore = "requires rtex (set LATTICE_RTEX to its executable) and TeX Live"]
    fn rtex_typesets_a_bibliography_above_the_project() {
        let folder = crate::test_support::TempDir::new("live-preview-above");
        folder.write("refs.bib", KNUTH);
        folder.write(
            "paper/main.tex",
            "\\documentclass{article}\\begin{document}See \\cite{knuth}.\n\\bibliographystyle{plain}\\bibliography{../refs}\\end{document}\n",
        );
        let bibliographies = rtex_bibliographies(&folder.join("paper"), "main.tex");
        assert!(
            bibliographies.iter().any(|bbl| bbl.contains("\\bibitem{knuth}")),
            "{bibliographies:?}"
        );
    }

    #[test]
    fn each_project_gets_its_own_build_folder_outside_it() {
        let main = Path::new("main.tex");
        let (Some(a), Some(b), Some(other_main)) = (
            build_dir(Path::new("/projects/a"), main),
            build_dir(Path::new("/projects/b"), main),
            build_dir(Path::new("/projects/a"), Path::new("thesis.tex")),
        ) else {
            return;
        };
        assert_ne!(a, b);
        assert_ne!(a, other_main);
        assert!(!a.starts_with("/projects/a"));
        assert_eq!(build_dir(Path::new("/projects/a"), main), Some(a));
    }

    /// The lines a fake rtex's output reaches the window as.
    #[cfg(unix)]
    fn forwarded(script: &str, stop_first: bool) -> Vec<serde_json::Value> {
        let mut child = Command::new("sh")
            .args(["-c", script])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let stdout = child.stdout.take().unwrap();
        let tail = Mutex::new(StderrTail::default());
        read_stderr(child.stderr.take().unwrap(), &tail);
        let child = Mutex::new(Some(child));
        if stop_first {
            let mut stopped = child.lock().unwrap().take().unwrap();
            let _ = stopped.wait();
        }
        let lines = Mutex::new(Vec::new());
        let sink = |body: StreamBody| {
            if let StreamBody::Json(line) = body {
                lines.lock().unwrap().push(serde_json::from_str(&line).unwrap());
            }
            Ok(())
        };
        forward_events(stdout, &sink, 3, &tail, &child);
        lines.into_inner().unwrap()
    }

    #[cfg(unix)]
    #[test]
    fn an_exit_of_its_own_reports_the_signal_and_the_stderr_tail() {
        let lines = forwarded(
            r#"echo '{"event":"EngineState"}'; echo 'out of memory' >&2; kill -9 $$"#,
            false,
        );
        assert_eq!(lines.len(), 2, "{lines:?}");
        let exited = &lines[1];
        assert_eq!(exited["event"], "SessionExited");
        assert_eq!(exited["session"], 3);
        assert_eq!(exited["signal"], 9);
        assert!(exited["code"].is_null(), "{exited}");
        assert_eq!(exited["stderr"], "out of memory");
    }

    #[cfg(unix)]
    #[test]
    fn an_exit_is_reported_while_another_process_holds_the_output() {
        let started = Instant::now();
        let lines = forwarded("sleep 8 2>/dev/null & kill -9 $$", false);
        assert!(started.elapsed() < Duration::from_secs(3), "{:?}", started.elapsed());
        assert_eq!(lines.last().unwrap()["signal"], 9, "{lines:?}");
    }

    #[cfg(unix)]
    #[test]
    fn an_exit_code_is_reported_and_a_requested_stop_is_not() {
        let lines = forwarded("exit 3", false);
        assert_eq!(lines.last().unwrap()["code"], 3, "{lines:?}");
        assert!(forwarded("exit 0", true).is_empty());
    }

    #[test]
    fn the_stderr_tail_keeps_the_last_lines() {
        let mut tail = StderrTail::default();
        for n in 0..30 {
            tail.push(format!("line {n}"));
        }
        let text = tail.text();
        assert!(text.starts_with("line 10\n"), "{text}");
        assert!(text.ends_with("line 29"), "{text}");
    }
}
