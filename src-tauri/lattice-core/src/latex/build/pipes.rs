//! Reading a run's output without waiting for a process that is no part of it.
//!
//! On macOS std cannot create a pipe close-on-exec atomically, so a child that
//! another thread starts at that moment inherits the write end. If that child
//! lives on, as a language server or a terminal does, the pipe never closes. So
//! a run's output also ends once its process has exited, its process group is
//! empty and the pipe holds nothing more.

use std::io::Read;
#[cfg(unix)]
use std::os::fd::AsRawFd as Descriptor;
#[cfg(windows)]
use std::os::windows::io::AsRawHandle as Descriptor;
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg_attr(windows, allow(dead_code))]
pub(super) struct RunEnd {
    group: u32,
    exited: AtomicBool,
}

impl RunEnd {
    /// `group` is the process group the run's first process leads.
    pub(super) fn new(group: u32) -> Self {
        Self { group, exited: AtomicBool::new(false) }
    }

    /// Call once the first process is reaped: until then it counts as a member
    /// of its own group.
    pub(super) fn process_exited(&self) {
        self.exited.store(true, Ordering::SeqCst);
    }

    pub(super) fn pipe<R: Read + Descriptor>(&self, pipe: R) -> RunPipe<'_, R> {
        RunPipe { pipe, run: self }
    }

    #[cfg(unix)]
    fn is_over(&self) -> bool {
        self.exited.load(Ordering::SeqCst)
            // SAFETY: signal 0 sends nothing; it only asks whether a member is left.
            && i32::try_from(self.group).is_ok_and(|group| unsafe { libc::kill(-group, 0) } != 0)
    }
}

pub(super) struct RunPipe<'a, R> {
    pipe: R,
    #[cfg_attr(windows, allow(dead_code))]
    run: &'a RunEnd,
}

impl<R: Read + Descriptor> Read for RunPipe<'_, R> {
    #[cfg(unix)]
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        const WAIT_MILLIS: libc::c_int = 100;
        loop {
            // Asked before the poll, so whatever the last member wrote is there
            // for the poll to find.
            let over = self.run.is_over();
            let mut wanted =
                libc::pollfd { fd: self.pipe.as_raw_fd(), events: libc::POLLIN, revents: 0 };
            // SAFETY: one initialised `pollfd`, and a count of one.
            match unsafe { libc::poll(&mut wanted, 1, if over { 0 } else { WAIT_MILLIS }) } {
                0 if over => return Ok(0),
                0 => {}
                1.. => return self.pipe.read(buffer),
                _ => return Err(std::io::Error::last_os_error()),
            }
        }
    }

    #[cfg(windows)]
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        self.pipe.read(buffer)
    }
}
