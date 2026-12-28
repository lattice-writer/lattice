//! The Unix socket transport (macOS and Linux).

use std::{
    collections::HashMap,
    fs,
    io::{BufRead, BufReader, Write},
    os::unix::{
        fs::PermissionsExt,
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::Duration,
};

use super::{
    Caller, ClientId, HANDSHAKE_TIMEOUT, Handler, Hello, MAX_CLIENTS, Observer, Presence, TOO_MANY,
    judge_hello, line_of,
    liveness::{self, Beat, Pulse},
    parse_error, ready, refusal, session_dir,
};

/// How often the accept loop looks for the stop flag.
const ACCEPT_POLL: Duration = Duration::from_millis(25);

/// The longest socket path a Unix socket can have (macOS's `sun_path` is 104
/// bytes including its terminating NUL, and Linux's is 108): a longer path is
/// bound in a shorter folder instead, which Settings shows.
pub(super) const MAX_SOCKET_PATH: usize = 100;

/// The streams of the connected clients, which a disconnect shuts.
type Streams = Arc<Mutex<HashMap<ClientId, UnixStream>>>;

/// Each client being served. One lock over all of them, so that a sweep's
/// decision to drop a connection and that connection taking up a request
/// cannot both happen.
type Clients = Arc<Mutex<HashMap<ClientId, Served>>>;

struct Served {
    /// Where the client's lines are written. A connection's answers and a
    /// line the host sends on its own ([`Stopper::push`]) share this lock, so
    /// two lines are never written into each other.
    out: Arc<Mutex<UnixStream>>,
    caller: Caller,
    /// From `notifications/initialized` on, for a caller that relays pings.
    pulse: Option<Pulse>,
    pings: u64,
    dropped: bool,
}

/// How long a write to a client may take. A program that stopped reading its
/// stdin must not hold up the app thread that pushes to it.
const WRITE_PATIENCE: Duration = Duration::from_secs(5);

/// Where a socket goes when the support folder's path is too long for one.
///
/// Linux gives each account `$XDG_RUNTIME_DIR` at 0700, which keeps other
/// accounts out by the folder; a bare `/tmp` is shared, so it is the last
/// resort there. macOS gives each account its own temporary folder at 0700.
/// In either, the socket's own 0600 is what keeps others out for certain.
pub(super) fn short_dir(
    runtime: Option<std::ffi::OsString>, temporary: PathBuf, name: &str,
) -> PathBuf {
    if cfg!(target_os = "linux")
        && let Some(runtime) = runtime
            .map(PathBuf::from)
            .filter(|dir| dir.is_absolute() && dir.join(name).as_os_str().len() <= MAX_SOCKET_PATH)
    {
        return runtime;
    }
    temporary
}

/// A listener bound to this session's socket.
pub struct SocketServer {
    listener: UnixListener,
    path: PathBuf,
    token: String,
    stop: Arc<AtomicBool>,
    streams: Streams,
    clients: Clients,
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
            // keeps the socket in a shorter folder of the account's own.
            _ => (
                short_dir(
                    std::env::var_os("XDG_RUNTIME_DIR"),
                    std::env::temp_dir(),
                    &format!("{token}.sock"),
                ),
                format!("{token}.sock"),
            ),
        };
        if dir == session_dir(data) {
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
        listener.set_nonblocking(true).map_err(|error| error.to_string())?;
        Ok(Self {
            listener,
            path,
            token: token.to_string(),
            stop: Arc::new(AtomicBool::new(false)),
            streams: Streams::default(),
            clients: Clients::default(),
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
            streams: self.streams.clone(),
            clients: self.clients.clone(),
        }
    }

    /// Serve connections until the [`Stopper`] asks otherwise. Each
    /// connection is handled on its own thread, so a client that keeps its
    /// connection open does not hold up the next one.
    pub fn serve(self, handler: Handler, observer: Observer) {
        let next = AtomicU64::new(1);
        while !self.stop.load(Ordering::SeqCst) {
            match self.listener.accept() {
                Ok((stream, _)) => {
                    // macOS hands an accepted socket the listener's own
                    // O_NONBLOCK, so a read that waits would fail instead of
                    // waiting: this connection reads normally.
                    let _ = stream.set_nonblocking(false);
                    let id = next.fetch_add(1, Ordering::SeqCst);
                    // Registered before the thread starts, so the count the
                    // limit reads includes every connection accepted so far.
                    {
                        let Ok(mut streams) = self.streams.lock() else {
                            break;
                        };
                        if streams.len() >= MAX_CLIENTS {
                            drop(streams);
                            refuse(stream, TOO_MANY);
                            continue;
                        }
                        match stream.try_clone() {
                            Ok(kept) => streams.insert(id, kept),
                            Err(_) => continue,
                        };
                        // A stop sets its flag before it cuts the registered
                        // streams, so one accepted while it ran is either cut
                        // there or sees the flag here; it must not be left to
                        // the handshake's timeout.
                        if self.stop.load(Ordering::SeqCst) {
                            let _ = stream.shutdown(std::net::Shutdown::Both);
                            break;
                        }
                    }
                    let (handler, observer, token, streams, clients) = (
                        handler.clone(),
                        observer.clone(),
                        self.token.clone(),
                        self.streams.clone(),
                        self.clients.clone(),
                    );
                    thread::spawn(move || {
                        if connection(stream, &token, id, &handler, &observer, &clients) {
                            observer(Presence::Left(id));
                        }
                        if let Ok(mut clients) = clients.lock() {
                            clients.remove(&id);
                        }
                        if let Ok(mut streams) = streams.lock() {
                            streams.remove(&id);
                        }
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

/// Ends a [`SocketServer`] from another thread, or one of its clients; the
/// socket goes with the server.
pub struct Stopper {
    stop: Arc<AtomicBool>,
    streams: Streams,
    clients: Clients,
}

impl Stopper {
    /// Stop accepting, and cut every client off: the socket's file goes, but
    /// a connection already made would otherwise stay served.
    pub fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Ok(streams) = self.streams.lock() {
            for stream in streams.values() {
                let _ = stream.shutdown(std::net::Shutdown::Both);
            }
        }
    }

    /// Send `message` to client `id` as a line of its own, between its
    /// answers, without a request asking for it. Whether it was written: a
    /// client that is not served, or that stopped reading, is cut off.
    pub fn push(&self, id: ClientId, message: &serde_json::Value) -> bool {
        let out = self.clients.lock().ok().and_then(|clients| Some(clients.get(&id)?.out.clone()));
        let Some(out) = out else {
            return false;
        };
        if send(&out, message).is_ok() {
            return true;
        }
        // A line half written would run into the next one.
        if let Ok(out) = out.lock() {
            let _ = out.shutdown(std::net::Shutdown::Both);
        }
        false
    }

    /// Cut one client off. It reads the end of its stream and its connection
    /// ends; it may connect again, which is the writer's to allow or not.
    pub fn disconnect(&self, id: ClientId) {
        if let Ok(streams) = self.streams.lock()
            && let Some(stream) = streams.get(&id)
        {
            let _ = stream.shutdown(std::net::Shutdown::Both);
        }
    }

    /// What client `id` said of itself; `None` once it has gone.
    pub fn caller(&self, id: ClientId) -> Option<Caller> {
        Some(self.clients.lock().ok()?.get(&id)?.caller)
    }

    /// Ping every idle connection, and drop those that stopped answering,
    /// which are returned. The app calls this every
    /// [`liveness::PING_EVERY`].
    pub fn sweep(&self) -> Vec<ClientId> {
        let Ok(mut clients) = self.clients.lock() else {
            return Vec::new();
        };
        let (mut pings, mut drops) = (Vec::new(), Vec::new());
        for (id, served) in clients.iter_mut() {
            match served.pulse.as_mut().map(Pulse::sweep) {
                Some(Beat::Ping) => {
                    served.pings += 1;
                    pings.push((*id, served.pings));
                }
                Some(Beat::Drop) if !served.dropped => {
                    served.dropped = true;
                    drops.push(*id);
                }
                _ => {}
            }
        }
        drop(clients);
        for (id, number) in pings {
            self.push(id, &liveness::ping(number));
        }
        for &id in &drops {
            self.push(id, &liveness::dropped());
            self.disconnect(id);
        }
        drops
    }
}

/// One client: the token line, then one message per line in and out. True
/// when the client joined, so that its leaving is announced.
fn connection(
    stream: UnixStream, token: &str, id: ClientId, handler: &Handler, observer: &Observer,
    clients: &Clients,
) -> bool {
    let Ok(read) = stream.try_clone() else {
        return false;
    };
    if stream.set_read_timeout(Some(HANDSHAKE_TIMEOUT)).is_err() {
        return false;
    }
    let mut reader = BufReader::new(read);
    let mut out = stream;
    let mut line = String::new();
    // A read that times out comes back as an error, which counts as nothing
    // read: the connection ends here and the slot goes back to the accept
    // loop.
    if reader.read_line(&mut line).unwrap_or(0) == 0 {
        return false;
    }
    // The token line is all the connection has read so far; the messages
    // after it may take as long as the writer's prompts do.
    let _ = reader.get_ref().set_read_timeout(None);
    let caller = match judge_hello(line.trim_end(), token) {
        Hello::Welcome(caller) => caller,
        Hello::Refuse(reason) => {
            refuse_line(&mut out, reason);
            return false;
        }
    };
    if write_line(&mut out, &ready()).is_err() {
        return false;
    }
    let _ = out.set_write_timeout(Some(WRITE_PATIENCE));
    let out = Arc::new(Mutex::new(out));
    if let Ok(mut clients) = clients.lock() {
        let served = Served { out: out.clone(), caller, pulse: None, pings: 0, dropped: false };
        clients.insert(id, served);
    }
    observer(Presence::Joined(id));
    for line in reader.lines() {
        let Ok(line) = line else { return true };
        let Ok(message) = serde_json::from_str::<serde_json::Value>(&line) else {
            if send(&out, &parse_error()).is_err() {
                return true;
            }
            continue;
        };
        let answered = liveness::answers_ping(&message);
        // A dropped connection's request is left alone: its bridge sends it
        // again on a new connection, and it must run once.
        if !with(clients, id, |served| {
            if let Some(pulse) = served.pulse.as_mut() {
                pulse.heard(answered);
                pulse.busy(true);
            }
            !served.dropped
        }) {
            return true;
        }
        let answer = if answered { None } else { handler(id, &message) };
        let first = with(clients, id, |served| {
            if let Some(pulse) = served.pulse.as_mut() {
                pulse.busy(false);
                return None;
            }
            if !served.caller.pings || message["method"] != "notifications/initialized" {
                return None;
            }
            // Asked at once, while it is certainly there, so that a
            // connection lost before the first sweep has still answered.
            let mut pulse = Pulse::default();
            let beat = pulse.sweep();
            served.pulse = Some(pulse);
            (beat == Beat::Ping).then(|| {
                served.pings += 1;
                served.pings
            })
        });
        // Idle before the answer leaves, so that whoever reads it finds the
        // connection free to be pinged.
        if let Some(answer) = answer
            && send(&out, &answer).is_err()
        {
            return true;
        }
        if let Some(number) = first
            && send(&out, &liveness::ping(number)).is_err()
        {
            return true;
        }
    }
    true
}

/// Run `change` on client `id`, if it is still served.
fn with<T: Default>(clients: &Clients, id: ClientId, change: impl FnOnce(&mut Served) -> T) -> T {
    clients.lock().ok().and_then(|mut clients| clients.get_mut(&id).map(change)).unwrap_or_default()
}

fn send(out: &Mutex<UnixStream>, value: &serde_json::Value) -> std::io::Result<()> {
    let mut out = out.lock().map_err(|_| std::io::Error::other("the writer is poisoned"))?;
    write_line(&mut out, value)
}

fn refuse(stream: UnixStream, reason: &str) {
    let mut stream = stream;
    refuse_line(&mut stream, reason);
}

fn refuse_line(out: &mut UnixStream, reason: &str) {
    let _ = write_line(out, &refusal(reason));
}

fn write_line(out: &mut UnixStream, value: &serde_json::Value) -> std::io::Result<()> {
    out.write_all(line_of(value).as_bytes())?;
    out.flush()
}
