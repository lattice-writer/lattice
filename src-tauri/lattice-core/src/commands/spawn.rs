//! Starting a child whose process group is stopped with SIGTERM.

use super::in_new_killable_process_group;
use std::process::{Child, Command};

/// Start the child as the leader of a new process group, so everything it
/// launches can be signalled together with `signal_process_group`.
///
/// The group is stopped with SIGTERM, so it must start able to receive it. A
/// child inherits the spawning thread's signal mask (std no longer clears it)
/// and any signal its parent ignores, and both happen: the GPUI app spawns
/// builds from libdispatch's worker threads, which block signals, and a Cocoa
/// app can ignore SIGTERM to take it as a quit. The whole group then shrugged
/// off the TERM that was to stop it, and a build that looped could not be
/// stopped.
///
/// On macOS neither may be undone with `pre_exec`: with one, std forks and
/// reports back through a pipe it cannot create close-on-exec atomically, and
/// a child another thread starts in that moment keeps `spawn` waiting until it
/// exits, before anyone can stop this one. So, as for
/// `in_new_killable_process_group`, a command whose PATH was set must name its
/// program by path (`resolve`).
pub(crate) fn spawn_in_new_process_group(command: &mut Command) -> std::io::Result<Child> {
    in_new_killable_process_group(command);
    #[cfg(target_os = "macos")]
    {
        spawn_unblocked(command)
    }
    #[cfg(not(target_os = "macos"))]
    {
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt as _;
            // SAFETY: `sigemptyset`, `pthread_sigmask` and `signal` are
            // async-signal-safe, the only calls made between fork and exec.
            unsafe {
                command.pre_exec(|| {
                    unblock_all_signals();
                    libc::signal(libc::SIGTERM, libc::SIG_DFL);
                    Ok(())
                });
            }
        }
        command.spawn()
    }
}

#[cfg(unix)]
fn unblock_all_signals() {
    let mut none = std::mem::MaybeUninit::<libc::sigset_t>::uninit();
    // SAFETY: the set is initialised by `sigemptyset` before it is read.
    unsafe {
        libc::sigemptyset(none.as_mut_ptr());
        libc::pthread_sigmask(libc::SIG_SETMASK, none.as_ptr(), std::ptr::null_mut());
    }
}

/// `posix_spawn`, which std uses here, hands the child the calling thread's
/// mask. The mask is cleared on a thread of its own because the caller's may
/// be a libdispatch worker, whose mask is not ours to change.
#[cfg(target_os = "macos")]
fn spawn_unblocked(command: &mut Command) -> std::io::Result<Child> {
    catch_an_ignored_sigterm();
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .name(spawner_name())
            .spawn_scoped(scope, || {
                unblock_all_signals();
                command.spawn()
            })?
            .join()
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
    })
}

/// Named for the caller, so a test can tell its own spawn from others'.
#[cfg(target_os = "macos")]
fn spawner_name() -> String {
    format!("spawn for {:?}", std::thread::current().id())
}

/// exec keeps an ignored signal ignored but resets a caught one, so an ignored
/// SIGTERM is caught by a handler that does nothing instead. This process
/// still takes no action on it, and the handler stays: putting `SIG_IGN` back
/// would race a spawn on another thread.
#[cfg(target_os = "macos")]
fn catch_an_ignored_sigterm() {
    extern "C" fn discard(_: libc::c_int) {}
    // SAFETY: both structs are zeroed, a valid `sigaction`, before use, and
    // the handler does nothing, so it is async-signal-safe.
    unsafe {
        let mut current: libc::sigaction = std::mem::zeroed();
        libc::sigaction(libc::SIGTERM, std::ptr::null(), &mut current);
        if current.sa_sigaction != libc::SIG_IGN {
            return;
        }
        let mut caught: libc::sigaction = std::mem::zeroed();
        caught.sa_sigaction = discard as extern "C" fn(libc::c_int) as libc::sighandler_t;
        caught.sa_flags = libc::SA_RESTART;
        libc::sigemptyset(&mut caught.sa_mask);
        libc::sigaction(libc::SIGTERM, &caught, std::ptr::null_mut());
    }
}

#[cfg(all(test, unix))]
mod tests;
