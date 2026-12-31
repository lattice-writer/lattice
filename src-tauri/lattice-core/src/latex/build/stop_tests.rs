//! Stop reaches a build wherever it is, including between two of its processes.

use super::*;
use crate::test_support::TempDir;
use std::time::Duration;

// `sleep` and `true` are on PATH on Windows only where Git's usr\bin is, so
// Windows uses commands of its own: `ping` waits a second between echoes.
#[cfg(not(windows))]
fn sleeper() -> Command {
    let mut command = Command::new("sleep");
    command.arg("5");
    command
}

#[cfg(windows)]
fn sleeper() -> Command {
    let mut command = Command::new("ping");
    command.args(["-n", "6", "127.0.0.1"]);
    command
}

/// A process that exits at once and successfully.
#[cfg(not(windows))]
fn quick() -> Command {
    let mut command = Command::new("true");
    command.arg("x");
    command
}

#[cfg(windows)]
fn quick() -> Command {
    let mut command = Command::new("cmd");
    command.args(["/C", "exit 0"]);
    command
}

fn run(active: &ActiveBuild) -> (bool, Duration) {
    let started = Instant::now();
    let (_, cancelled) =
        run_tracked(sleeper(), active, &BuildSteps::silent(), "start: ", "wait: ").unwrap();
    (cancelled, started.elapsed())
}

#[test]
fn a_stop_between_two_processes_stops_the_next_one() {
    let active = ActiveBuild::default();
    let session = BuildSession::open(&active);
    // No process is running: latexmk has exited and its rerun has not started.
    assert_eq!(abort(&active), Ok(true));
    let (cancelled, took) = run(&active);
    assert!(cancelled);
    assert!(took < Duration::from_secs(3), "the next process ran for {took:?}");
    // And every process after it, until the build ends.
    assert!(run(&active).0);
    drop(session);
}

#[test]
fn a_stop_ends_with_its_build() {
    let active = ActiveBuild::default();
    let session = BuildSession::open(&active);
    assert_eq!(abort(&active), Ok(true));
    drop(session);
    let (_, cancelled) =
        run_tracked(quick(), &active, &BuildSteps::silent(), "start: ", "wait: ").unwrap();
    assert!(!cancelled);
}

#[test]
fn a_stop_with_no_build_running_is_not_recorded() {
    let active = ActiveBuild::default();
    assert_eq!(abort(&active), Ok(false));
    let (_, cancelled) =
        run_tracked(quick(), &active, &BuildSteps::silent(), "start: ", "wait: ").unwrap();
    assert!(!cancelled);
}

#[test]
fn a_build_between_two_processes_counts_as_running() {
    let active = ActiveBuild::default();
    assert!(!is_running(&active));
    let session = BuildSession::open(&active);
    // A restart now would cut off the rerun still to come.
    assert!(is_running(&active));
    drop(session);
    assert!(!is_running(&active));
}

/// A shell that leaves `sleep` holding its output from outside its process
/// group (`set -m` gives a background job its own), as a child another thread
/// started does when it inherits the pipe. Prints that holder's pid, then `rest`.
/// macOS only: Ubuntu's `sh` turns job control off without a terminal.
#[cfg(target_os = "macos")]
fn with_a_foreign_holder(rest: &str) -> Command {
    let mut command = Command::new("/bin/sh");
    command.args(["-c", &format!("set -m; sleep 20 & echo $!; set +m; {rest}")]);
    command
}

/// Ends the holder `output` names, and says whether it was still running: the
/// run must have returned without waiting for it.
#[cfg(target_os = "macos")]
fn end_holder(output: &std::process::Output) -> bool {
    let printed = String::from_utf8_lossy(&output.stdout);
    let pid: i32 = printed.lines().next().unwrap().parse().unwrap();
    // SAFETY: signals the one process the test started.
    unsafe { libc::kill(pid, libc::SIGKILL) == 0 }
}

#[test]
#[cfg(target_os = "macos")]
fn a_stop_does_not_wait_for_a_foreign_process_holding_the_output() {
    let active = ActiveBuild::default();
    let session = BuildSession::open(&active);
    let started = Instant::now();
    let (output, cancelled) = std::thread::scope(|scope| {
        scope.spawn(|| {
            std::thread::sleep(Duration::from_millis(500));
            abort(&active).unwrap();
        });
        let command = with_a_foreign_holder("sleep 20");
        run_tracked(command, &active, &BuildSteps::silent(), "start: ", "wait: ").unwrap()
    });
    assert!(end_holder(&output), "waited {:?} for the holder", started.elapsed());
    assert!(cancelled);
    drop(session);
}

#[test]
#[cfg(target_os = "macos")]
fn a_finished_run_keeps_its_output_while_a_foreign_process_holds_it() {
    let active = ActiveBuild::default();
    let command = with_a_foreign_holder("echo done; echo warned >&2");
    let (output, cancelled) =
        run_tracked(command, &active, &BuildSteps::silent(), "start: ", "wait: ").unwrap();
    assert!(end_holder(&output), "waited for the holder");
    assert!(!cancelled);
    assert!(String::from_utf8_lossy(&output.stdout).ends_with("done\n"));
    assert_eq!(output.stderr, b"warned\n");
}

/// Cleaning a failed build's leftovers is part of the next build: Stop ends
/// latexmk there, and nothing is typeset again.
#[test]
#[ignore = "requires latexmk and pdfLaTeX"]
fn a_stop_while_a_failed_build_is_cleaned_ends_the_build_there() {
    let root = TempDir::new("latex-stop-clean");
    project::write_manifest(&root, &project::default_manifest("paper")).unwrap();
    root.write(
        "main.tex",
        "\\documentclass{article}\n\\begin{document}\n\\undefinedmacro\n\\end{document}\n",
    );
    let active = ActiveBuild::default();
    let steps = BuildSteps::silent();
    let again = || build(&root, false, false, &active, None, &steps, AuxFiles::Beside).unwrap();
    assert!(!again().success);
    // From here latexmk's clean hangs, and any later run says it ran.
    root.write(
        ".latexmkrc",
        "if (grep { $_ eq '-c' } @ARGV) { open(my $f, '>', 'cleaning'); close $f; sleep 60; }\n\
         elsif (-e 'cleaning') { open(my $f, '>', 'rebuilt'); close $f; }\n",
    );

    let started = Instant::now();
    let result = std::thread::scope(|scope| {
        let builder = scope.spawn(again);
        while !root.join("cleaning").exists() && !builder.is_finished() {
            std::thread::yield_now();
        }
        abort(&active).unwrap();
        builder.join().unwrap()
    });

    assert!(root.join("cleaning").exists(), "{}", result.log);
    assert_eq!(result.diagnostics[0].code, Some("build-cancelled"));
    assert!(!root.join("rebuilt").exists(), "the build ran again after the stop");
    assert!(started.elapsed() < Duration::from_secs(40), "the clean ran on");
}
