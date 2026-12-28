use super::spawn_in_new_process_group;
use crate::commands::{signal_process_group, KILL_SIGNAL, TERM_SIGNAL};
use std::process::Command;

/// A build's Stop is a SIGTERM to its process group. The GPUI app spawns
/// builds from libdispatch worker threads, which block signals, and a
/// Cocoa app may ignore SIGTERM; a child inherits both, so without the
/// reset at spawn the group shrugged off the TERM and a looping build
/// could not be stopped. Oracle: POSIX — a process with SIGTERM at its
/// default disposition and unblocked dies of it.
#[test]
fn a_group_spawned_with_sigterm_blocked_and_ignored_still_stops_on_term() {
    use std::os::unix::process::ExitStatusExt as _;
    use std::time::{Duration, Instant};

    let mut child = std::thread::spawn(|| unsafe {
        let mut blocked = std::mem::MaybeUninit::<libc::sigset_t>::uninit();
        libc::sigemptyset(blocked.as_mut_ptr());
        libc::sigaddset(blocked.as_mut_ptr(), libc::SIGTERM);
        libc::pthread_sigmask(libc::SIG_BLOCK, blocked.as_ptr(), std::ptr::null_mut());
        let previous = libc::signal(libc::SIGTERM, libc::SIG_IGN);
        let mut sleeper = Command::new("sleep");
        sleeper.arg("30");
        let spawned = spawn_in_new_process_group(&mut sleeper);
        libc::signal(libc::SIGTERM, previous);
        spawned.unwrap()
    })
    .join()
    .unwrap();

    signal_process_group(child.id(), TERM_SIGNAL);
    let deadline = Instant::now() + Duration::from_secs(5);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break Some(status);
        }
        if Instant::now() > deadline {
            break None;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    if status.is_none() {
        signal_process_group(child.id(), KILL_SIGNAL);
        let _ = child.wait();
    }
    assert_eq!(
        status.and_then(|status| status.signal()),
        Some(libc::SIGTERM),
        "the group must die of the TERM"
    );
}

/// Another child started at the same moment can hold a forking `spawn` open
/// for as long as it lives, before the build can be registered for Stop.
/// `posix_spawn` runs no `atfork` handler, so the count shows which ran.
#[cfg(target_os = "macos")]
#[test]
fn a_group_stopped_with_term_is_started_without_forking() {
    use std::os::unix::process::CommandExt as _;
    use std::sync::atomic::{AtomicU32, Ordering};

    static FORKS: AtomicU32 = AtomicU32::new(0);
    static SPAWNER: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    extern "C" fn count() {
        if std::thread::current().name() == SPAWNER.get().map(String::as_str) {
            FORKS.fetch_add(1, Ordering::Relaxed);
        }
    }
    SPAWNER.set(super::spawner_name()).unwrap();
    // SAFETY: the handler runs in the parent before the fork and only reads
    // the forking thread's name and bumps an atomic.
    assert_eq!(unsafe { libc::pthread_atfork(Some(count), None, None) }, 0);
    let start = |command: &mut Command| {
        assert!(spawn_in_new_process_group(command).unwrap().wait().unwrap().success());
    };
    // With a search path and a folder set, as a build's latexmk is.
    let mut command = crate::commands::with_child_path(Command::new("/bin/sh"));
    command.current_dir(std::env::temp_dir()).args(["-c", "true"]);
    start(&mut command);
    assert_eq!(FORKS.load(Ordering::Relaxed), 0, "the child was started by forking");

    // The count does see a fork from the same thread.
    let mut forked = Command::new("/usr/bin/true");
    // SAFETY: the callback does nothing.
    unsafe { forked.pre_exec(|| Ok(())) };
    start(&mut forked);
    assert_eq!(FORKS.load(Ordering::Relaxed), 1);
}
