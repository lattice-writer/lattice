//! The Unix socket the app listens on while the MCP host is enabled: the one
//! place a native CLI's bridge (`src/bin/lattice-mcp-bridge.rs`) reaches
//! Lattice, and the only door into the tool registry from outside the app.
//!
//! The door is small on purpose. The socket lives in the app's own support
//! folder, in a directory only its owner may read (0700) and at 0600, so the
//! operating system already keeps other accounts out; its name carries a
//! per-session token the app prints in Settings › Agent › MCP's MCP host section, and a
//! client must present that token in a first line before a single MCP message
//! is read. One client at a time: a second connection is refused with a line
//! saying so, which keeps a stray `claude` in another terminal from fighting
//! the one the writer is using.
//!
//! Nothing here knows what a tool is: [`SocketServer::serve`] takes a handler
//! that answers one message with one message (or none, for a notification),
//! so the handshake, the token and the single-client rule are tested without
//! a window.

use std::{
    fs,
    io::{BufRead, BufReader, Write},
    os::unix::{
        fs::PermissionsExt,
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

/// How often the accept loop looks for the stop flag.
const ACCEPT_POLL: Duration = Duration::from_millis(25);

/// How long an accepted connection has to present the token. The single
/// client slot is claimed at accept, so a client that connects and then says
/// nothing (a `claude` suspended mid-line, a stray `nc`) would otherwise hold
/// the only slot until the app is restarted. A live session may sit idle
/// between prompts for hours, so the message loop after the handshake has no
/// timeout of its own.
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);

/// The longest socket path a Unix socket can have (macOS's `sun_path` is 104
/// bytes including its terminating NUL, and Linux's is 108): a longer path is
/// bound in the temporary folder instead, which the app's own folder is a
/// fallback for, and Settings shows whichever it is.
const MAX_SOCKET_PATH: usize = 100;

/// Answers one message; `None` when it takes no answer.
pub type Handler = Arc<dyn Fn(&serde_json::Value) -> Option<serde_json::Value> + Send + Sync>;

/// The folder a session's socket lives in, inside the app's support folder.
pub fn session_dir(data: &Path) -> PathBuf {
    data.join("mcp")
}

/// A fresh per-session token: 64 random bits, hex, as a socket's name. Short
/// enough that the app's own support folder, which can be long, still holds
/// the socket.
pub fn new_token() -> String {
    uuid::Uuid::new_v4().simple().to_string()[..16].to_string()
}

/// A listener bound to this session's socket.
pub struct SocketServer {
    listener: UnixListener,
    path: PathBuf,
    token: String,
    stop: Arc<AtomicBool>,
}

impl SocketServer {
    /// Bind the session's socket, creating its folder.
    pub fn bind(data: &Path, token: &str) -> Result<Self, String> {
        let (dir, name) = match session_dir(data).join(format!("{token}.sock")) {
            candidate if candidate.as_os_str().len() <= MAX_SOCKET_PATH => {
                (session_dir(data), format!("{token}.sock"))
            }
            // A support folder deep enough to overflow a socket's path (a
            // household with long names, or a state folder set elsewhere)
            // keeps the socket in the user's temporary folder. That folder's
            // mode is the system's to decide (macOS gives each account its
            // own at 0700, a bare /tmp is shared), so what keeps another
            // account out here is the socket's own 0600, not the folder.
            _ => (std::env::temp_dir(), format!("{token}.sock")),
        };
        if dir != std::env::temp_dir() {
            fs::create_dir_all(&dir).map_err(|error| format!("{dir:?}: {error}"))?;
            fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))
                .map_err(|error| format!("{dir:?}: {error}"))?;
        }
        let path = dir.join(name);
        // A socket left by a run that died holds no state, and binding over
        // it would fail: the name is this session's alone.
        let _ = fs::remove_file(&path);
        let listener = UnixListener::bind(&path).map_err(|error| format!("{path:?}: {error}"))?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600))
            .map_err(|error| format!("{path:?}: {error}"))?;
        listener
            .set_nonblocking(true)
            .map_err(|error| error.to_string())?;
        Ok(Self {
            listener,
            path,
            token: token.to_string(),
            stop: Arc::new(AtomicBool::new(false)),
        })
    }

    pub fn socket_path(&self) -> &Path {
        &self.path
    }

    /// A handle that ends the server from another thread, and the socket with
    /// it.
    pub fn stopper(&self) -> Stopper {
        Stopper {
            stop: self.stop.clone(),
        }
    }

    /// Serve connections until the [`Stopper`] asks otherwise. Each
    /// connection is handled on its own thread, so a client that keeps its
    /// connection open does not stop the next one from being refused.
    pub fn serve(self, handler: Handler) {
        let busy = Arc::new(AtomicBool::new(false));
        while !self.stop.load(Ordering::SeqCst) {
            match self.listener.accept() {
                Ok((stream, _)) => {
                    // macOS hands an accepted socket the listener's own
                    // O_NONBLOCK, so a read that waits would fail instead of
                    // waiting: this connection reads normally.
                    let _ = stream.set_nonblocking(false);
                    if busy.swap(true, Ordering::SeqCst) {
                        refuse(stream, "Lattice's MCP host already has a client.");
                        continue;
                    }
                    let (handler, token, busy) =
                        (handler.clone(), self.token.clone(), busy.clone());
                    thread::spawn(move || {
                        connection(stream, &token, handler);
                        busy.store(false, Ordering::SeqCst);
                    });
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(ACCEPT_POLL);
                }
                // The socket was removed under us (the app is quitting): out.
                Err(_) => break,
            }
        }
        let _ = fs::remove_file(&self.path);
    }
}

/// Ends a [`SocketServer`] from another thread; the socket goes with it.
pub struct Stopper {
    stop: Arc<AtomicBool>,
}

impl Stopper {
    pub fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

/// One client: the token line, then one message per line in and out.
fn connection(stream: UnixStream, token: &str, handler: Handler) {
    let Ok(read) = stream.try_clone() else {
        return;
    };
    if stream.set_read_timeout(Some(HANDSHAKE_TIMEOUT)).is_err() {
        return;
    }
    let mut reader = BufReader::new(read);
    let mut out = stream;
    let mut line = String::new();
    // A read that times out comes back as an error, which counts as nothing
    // read: the connection ends here and the slot goes back to the accept
    // loop.
    if reader.read_line(&mut line).unwrap_or(0) == 0 {
        return;
    }
    // The token line is all the connection has read so far; the messages
    // after it may take as long as the writer's prompts do.
    let _ = reader.get_ref().set_read_timeout(None);
    match token_of(line.trim_end()) {
        Some(presented) if presented == token => {}
        Some(_) => return refuse_line(&mut out, "Lattice's MCP host refused that token."),
        None => {
            return refuse_line(
                &mut out,
                "Lattice's MCP host needs the session token first.",
            );
        }
    }
    if write_line(&mut out, &serde_json::json!({ "lattice": "ready" })).is_err() {
        return;
    }
    for line in reader.lines() {
        let Ok(line) = line else { return };
        let Ok(message) = serde_json::from_str::<serde_json::Value>(&line) else {
            let error = serde_json::json!({
                "jsonrpc": "2.0",
                "id": serde_json::Value::Null,
                "error": { "code": -32700, "message": "Lattice could not parse that message." },
            });
            if write_line(&mut out, &error).is_err() {
                return;
            }
            continue;
        };
        let Some(answer) = handler(&message) else {
            continue;
        };
        if write_line(&mut out, &answer).is_err() {
            return;
        }
    }
}

/// The token a first line presents, from `{"lattice":"hello","token":"…"}`.
fn token_of(line: &str) -> Option<String> {
    let hello: serde_json::Value = serde_json::from_str(line).ok()?;
    if hello.get("lattice")?.as_str()? != "hello" {
        return None;
    }
    Some(hello.get("token")?.as_str()?.to_string())
}

fn refuse(stream: UnixStream, reason: &str) {
    let mut stream = stream;
    refuse_line(&mut stream, reason);
}

fn refuse_line(out: &mut UnixStream, reason: &str) {
    let _ = write_line(
        out,
        &serde_json::json!({ "lattice": "error", "message": reason }),
    );
}

fn write_line(out: &mut UnixStream, value: &serde_json::Value) -> std::io::Result<()> {
    let mut line = serde_json::to_string(value).unwrap_or_else(|_| "{}".to_string());
    line.push('\n');
    out.write_all(line.as_bytes())?;
    out.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn echo(message: &Value) -> Option<Value> {
        Some(json!({ "jsonrpc": "2.0", "id": message["id"].clone(), "result": { "echo": true } }))
    }

    fn hello(stream: &mut UnixStream, token: &str) -> String {
        writeln!(stream, "{}", json!({ "lattice": "hello", "token": token })).unwrap();
        stream.flush().unwrap();
        read_line(stream)
    }

    fn read_line(stream: &mut UnixStream) -> String {
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        line.trim_end().to_string()
    }

    #[test]
    fn the_right_token_opens_the_session_and_a_message_is_answered() {
        let dir = tempfile::tempdir().unwrap();
        let token = new_token();
        let server = SocketServer::bind(dir.path(), &token).unwrap();
        let path = server.socket_path().to_path_buf();
        let stopper = server.stopper();
        thread::spawn(move || server.serve(Arc::new(echo)));
        let mut stream = UnixStream::connect(&path).unwrap();
        let ready: Value = serde_json::from_str(&hello(&mut stream, &token)).unwrap();
        assert_eq!(ready["lattice"], "ready");
        writeln!(
            stream,
            "{}",
            json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" })
        )
        .unwrap();
        stream.flush().unwrap();
        let answer: Value = serde_json::from_str(&read_line(&mut stream)).unwrap();
        assert_eq!(answer["id"], 1);
        assert_eq!(answer["result"]["echo"], true);
        stopper.stop();
    }

    #[test]
    fn a_wrong_token_and_no_token_are_both_refused() {
        let dir = tempfile::tempdir().unwrap();
        let token = new_token();
        let server = SocketServer::bind(dir.path(), &token).unwrap();
        let path = server.socket_path().to_path_buf();
        let stopper = server.stopper();
        thread::spawn(move || server.serve(Arc::new(echo)));

        let mut wrong = UnixStream::connect(&path).unwrap();
        let answer: Value = serde_json::from_str(&hello(&mut wrong, "not-the-token")).unwrap();
        assert_eq!(answer["lattice"], "error");
        assert!(
            answer["message"].as_str().unwrap().contains("token"),
            "{answer}"
        );

        // A client that starts with an MCP message instead of the token.
        let mut bare = UnixStream::connect(&path).unwrap();
        writeln!(
            bare,
            "{}",
            json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize" })
        )
        .unwrap();
        bare.flush().unwrap();
        let answer: Value = serde_json::from_str(&read_line(&mut bare)).unwrap();
        assert_eq!(answer["lattice"], "error");
        assert!(
            answer["message"]
                .as_str()
                .unwrap()
                .contains("session token"),
            "{answer}"
        );
        stopper.stop();
    }

    #[test]
    fn a_second_client_is_refused_while_the_first_is_connected() {
        let dir = tempfile::tempdir().unwrap();
        let token = new_token();
        let server = SocketServer::bind(dir.path(), &token).unwrap();
        let path = server.socket_path().to_path_buf();
        let stopper = server.stopper();
        thread::spawn(move || server.serve(Arc::new(echo)));
        let mut first = UnixStream::connect(&path).unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&hello(&mut first, &token)).unwrap()["lattice"],
            "ready"
        );
        let mut second = UnixStream::connect(&path).unwrap();
        let refused: Value = serde_json::from_str(&hello(&mut second, &token)).unwrap();
        assert_eq!(refused["lattice"], "error");
        assert!(
            refused["message"]
                .as_str()
                .unwrap()
                .contains("already has a client"),
            "{refused}"
        );
        // Once the first goes, the next one is served. The connection's
        // thread clears the client slot as it ends, so the retry waits for it.
        drop(first);
        let ready = (0..40)
            .find_map(|_| {
                let mut third = UnixStream::connect(&path).ok()?;
                let answer: Value = serde_json::from_str(&hello(&mut third, &token)).ok()?;
                (answer["lattice"] == "ready")
                    .then_some(answer)
                    .or_else(|| {
                        thread::sleep(Duration::from_millis(25));
                        None
                    })
            })
            .expect("the next client is served once the first has gone");
        assert_eq!(ready["lattice"], "ready", "{ready}");
        stopper.stop();
    }

    #[test]
    fn the_folder_and_its_socket_are_the_owners_alone() {
        let dir = tempfile::tempdir().unwrap();
        let server = SocketServer::bind(dir.path(), &new_token()).unwrap();
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&session_dir(dir.path())), 0o700);
        assert_eq!(mode(server.socket_path()), 0o600);
    }

    // A support folder deep enough that the socket's path would not fit a
    // Unix socket's `sun_path` still serves, from the temporary folder.
    #[test]
    fn a_folder_too_deep_for_a_socket_falls_back_to_the_temporary_one() {
        let deep = std::env::temp_dir()
            .join("x".repeat(60))
            .join("y".repeat(60));
        let server = SocketServer::bind(&deep, &new_token()).unwrap();
        assert_eq!(
            server.socket_path().parent(),
            Some(std::env::temp_dir().as_path())
        );
        assert!(server.socket_path().as_os_str().len() <= MAX_SOCKET_PATH);
        let mode = fs::metadata(server.socket_path())
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
    }

    #[test]
    fn a_socket_left_by_a_dead_run_is_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let token = new_token();
        let first = SocketServer::bind(dir.path(), &token).unwrap();
        let path = first.socket_path().to_path_buf();
        drop(first);
        assert!(path.exists(), "dropping the listener leaves the file");
        let second = SocketServer::bind(dir.path(), &token).expect("a stale socket is replaced");
        assert_eq!(second.socket_path(), path);
    }
}
