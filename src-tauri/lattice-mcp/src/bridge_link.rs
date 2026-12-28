//! One connection from the bridge to the host (`bin/lattice-mcp-bridge.rs`,
//! which includes this file by path): the handshake, a line each way, and on
//! Unix the thread that reads what the host sends.

#[cfg(unix)]
use std::sync::Arc;
use std::{
    io::{BufRead, BufReader, Write},
    path::Path,
    sync::mpsc,
};

use serde_json::{Value, json};

#[cfg(unix)]
use super::liveness;

/// The host's end of the connection: a Unix socket, or on Windows the
/// named pipe. The pipe is opened as a file, and a synchronous handle is
/// right for it here: the bridge writes a request, then reads its answer,
/// and never reads and writes the same pipe at once.
#[cfg(unix)]
type Stream = std::os::unix::net::UnixStream;
#[cfg(windows)]
type Stream = std::fs::File;

#[cfg(unix)]
fn open_stream(socket: &Path, _: u32) -> std::io::Result<Stream> {
    Stream::connect(socket)
}

/// Open the pipe. Between one client connecting and the host making the
/// next instance, every instance is busy; two agents starting together
/// meet that, so a busy pipe is retried for a moment.
#[cfg(windows)]
fn open_pipe(socket: &Path) -> std::io::Result<std::fs::File> {
    use windows_sys::Win32::Foundation::ERROR_PIPE_BUSY;

    let mut attempts = 0;
    loop {
        match std::fs::OpenOptions::new().read(true).write(true).open(socket) {
            Err(error) if error.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) && attempts < 40 => {
                attempts += 1;
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
            other => return other,
        }
    }
}

/// Open the pipe, then ask the system which process serves it: another
/// program that created a pipe of the same name first is not Lattice, and
/// must not be sent the session token.
#[cfg(windows)]
fn open_stream(socket: &Path, host_pid: u32) -> std::io::Result<Stream> {
    use std::os::windows::io::AsRawHandle as _;

    use windows_sys::Win32::System::Pipes::GetNamedPipeServerProcessId;

    let pipe = open_pipe(socket)?;
    let mut server = 0u32;
    // SAFETY: the handle is the open pipe, and `server` is a local.
    let known =
        unsafe { GetNamedPipeServerProcessId(pipe.as_raw_handle().cast(), &mut server) } != 0;
    if host_pid != 0 && (!known || server != host_pid) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "the pipe is not served by the Lattice process the session file names",
        ));
    }
    Ok(pipe)
}

/// Write one line to the client, whole: the answers and the lines the
/// host sends on its own come from two threads, and their lines must not
/// run into each other.
pub fn emit(line: &str) -> std::io::Result<()> {
    let mut out = std::io::stdout().lock();
    writeln!(out, "{line}")?;
    out.flush()
}

/// Whether a line from the host is one it sent without a request: it
/// names a method, where an answer carries a result or an error.
fn unsolicited(line: &str) -> bool {
    serde_json::from_str::<Value>(line).is_ok_and(|message| message.get("method").is_some())
}

/// Where a link's answers come from. On Unix a thread reads the host's
/// lines as they arrive, so a notification reaches the client while the
/// client is idle. A Windows pipe is a synchronous handle, which queues a
/// write behind a read that waits: there the bridge reads only after it
/// has written, and relays what queued up while it was idle then.
#[cfg(unix)]
type Answers = std::sync::mpsc::Receiver<String>;
#[cfg(windows)]
type Answers = (std::io::Lines<BufReader<Stream>>, bool);

/// One connection to the host, past its handshake.
pub struct Link {
    write: Stream,
    answers: Answers,
    pub token: String,
    /// Set when the host's end closed, which the thread reading it sees
    /// while the client is idle.
    #[cfg(unix)]
    ended: Arc<std::sync::atomic::AtomicBool>,
    /// Set when the host said it was dropping this connection for not
    /// answering its pings.
    #[cfg(unix)]
    unanswered: Arc<std::sync::atomic::AtomicBool>,
}

impl Link {
    /// `relay`: pass the host's own lines on to stdout, which only the
    /// MCP server does; the command-line forms print their own output.
    /// `lost` is told when the connection ends, on Unix, where a thread
    /// reads it.
    pub fn open(
        socket: &Path, token: &str, host_pid: u32, relay: bool, lost: Option<mpsc::Sender<()>>,
    ) -> Result<Self, String> {
        let stream = open_stream(socket, host_pid).map_err(|error| {
            format!("Lattice is not running with the MCP host on ({}): {error}", socket.display())
        })?;
        let answer = stream.try_clone().map_err(|error| error.to_string())?;
        let mut write = stream;
        let mut read = BufReader::new(answer).lines();
        writeln!(write, "{}", hello(token))
            .and_then(|()| write.flush())
            .map_err(|_| "Lattice closed the session.".to_string())?;
        let ready = read.next().transpose().map_err(|error| error.to_string())?.unwrap_or_default();
        let ready: Option<Value> = serde_json::from_str(&ready).ok();
        if ready.as_ref().and_then(|ready| ready["lattice"].as_str()) != Some("ready") {
            return Err("Lattice refused the session.".to_string());
        }
        #[cfg(unix)]
        let ended = Arc::new(std::sync::atomic::AtomicBool::new(false));
        #[cfg(unix)]
        let unanswered = Arc::new(std::sync::atomic::AtomicBool::new(false));
        #[cfg(unix)]
        let answers = {
            let (lines, answers) = mpsc::channel();
            let ended = ended.clone();
            let unanswered = unanswered.clone();
            std::thread::spawn(move || {
                for line in read.map_while(Result::ok) {
                    if unsolicited(&line) {
                        if line.contains(liveness::DROPPED) {
                            unanswered.store(true, std::sync::atomic::Ordering::SeqCst);
                        } else if relay {
                            let _ = emit(&line);
                        }
                    } else if lines.send(line).is_err() {
                        break;
                    }
                }
                // Marked before `lost` is told, so the watcher it wakes
                // finds this link ended.
                ended.store(true, std::sync::atomic::Ordering::SeqCst);
                if let Some(lost) = lost {
                    let _ = lost.send(());
                }
            });
            answers
        };
        // A pipe is read only during an exchange, so nothing sees its end
        // while the client is idle.
        #[cfg(windows)]
        let answers = {
            drop(lost);
            (read, relay)
        };
        Ok(Self {
            write,
            answers,
            token: token.to_string(),
            #[cfg(unix)]
            ended,
            #[cfg(unix)]
            unanswered,
        })
    }

    /// Whether the host's end has closed.
    #[cfg(unix)]
    pub fn ended(&self) -> bool {
        self.ended.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Whether the connection, now ending, was dropped for silence. Its
    /// last lines are read first, as a write can fail before them.
    #[cfg(unix)]
    pub fn dropped_unanswered(&mut self) -> bool {
        while self.answers.recv().is_ok() {}
        self.unanswered.load(std::sync::atomic::Ordering::SeqCst)
    }

    #[cfg(windows)]
    pub fn dropped_unanswered(&mut self) -> bool {
        false
    }

    pub fn send(&mut self, line: &str) -> Result<(), ()> {
        writeln!(self.write, "{line}").map_err(|_| ())?;
        self.write.flush().map_err(|_| ())
    }

    /// Send a message; when it takes an answer, the line that comes back.
    /// `Err` means the connection is gone.
    pub fn exchange(&mut self, line: &str, expects_reply: bool) -> Result<Option<String>, ()> {
        self.send(line)?;
        if !expects_reply {
            return Ok(None);
        }
        self.answer().map(Some)
    }

    /// The next answer. A thread's end is the connection's.
    #[cfg(unix)]
    pub fn answer(&mut self) -> Result<String, ()> {
        self.answers.recv().map_err(|_| ())
    }

    #[cfg(windows)]
    pub fn answer(&mut self) -> Result<String, ()> {
        let (lines, relay) = &mut self.answers;
        loop {
            match lines.next() {
                Some(Ok(line)) if unsolicited(&line) => {
                    if *relay {
                        let _ = emit(&line);
                    }
                }
                Some(Ok(line)) => return Ok(line),
                _ => return Err(()),
            }
        }
    }
}

/// The first line on a connection. On Unix, where a thread reads the host's
/// lines while the client is idle, it also says that pings will be relayed,
/// and from where this bridge was started over SSH.
fn hello(token: &str) -> Value {
    let mut hello = json!({ "lattice": "hello", "token": token });
    if cfg!(unix) {
        hello["pings"] = json!(true);
        if let Ok(ssh) = std::env::var("SSH_CONNECTION") {
            hello["from"] = json!(ssh.split_whitespace().next());
        }
    }
    hello
}
