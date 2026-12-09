//! `lattice-mcp-bridge`: the tiny process a native CLI launches to reach
//! Lattice's workspace tools over MCP (lattice#1454).
//!
//! - `lattice-mcp-bridge` with no argument is the MCP server for a client that
//!   speaks stdio. It finds the running app through the session file the host
//!   writes (`mcp/session.rs`), so registering it once (`claude mcp add
//!   lattice -- lattice-mcp-bridge`) outlives restarts of Lattice: when the app
//!   restarts, the bridge connects to the new session and carries on.
//! - `lattice-mcp-bridge tools` lists the tools and what each takes.
//! - `lattice-mcp-bridge call <tool> [json]` runs one tool with its arguments
//!   as a JSON object, prints its answer, and exits 1 when the call was
//!   refused. These two serve an agent that has a shell and no MCP.
//! - `lattice-mcp-bridge <socket-path> [token]` is the older form, tied to
//!   one session's socket.
//!
//! It carries bytes and nothing else: one JSON-RPC message per line to the
//! app's Unix socket, and an answer back for every message that has an `id`.
//! The protocol, the tools and everything a call does live in the app
//! (`src/mcp*`), so the bridge cannot drift from it. Its first line is
//! Lattice's session handshake, not an MCP message; the app refuses a
//! connection whose token does not match.
//!
//! A program the writer disconnects from the title bar gets its socket closed
//! and the same session still answers on a new one, so the bridge does not
//! reconnect to a session it already held: only a new session (a restart)
//! brings it back.

#[cfg(unix)]
#[allow(dead_code)]
#[path = "../mcp/session.rs"]
mod session;

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let outcome = match args.first().map(String::as_str) {
        None => cli::stdio(None),
        Some("tools") if args.len() == 1 => cli::tools(),
        Some("call") if (2..=3).contains(&args.len()) => {
            cli::call(&args[1], args.get(2).map(String::as_str))
        }
        Some("--help" | "-h" | "help") => {
            print!("{}", cli::USAGE);
            return ExitCode::SUCCESS;
        }
        Some(socket) if socket.contains('/') || socket.ends_with(".sock") => {
            cli::stdio(Some((socket.to_string(), args.get(1).cloned())))
        }
        Some(_) => {
            eprint!("{}", cli::USAGE);
            return ExitCode::from(2);
        }
    };
    match outcome {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            eprintln!("lattice-mcp-bridge: {error}");
            ExitCode::from(1)
        }
    }
}

#[cfg(not(unix))]
mod cli {
    pub const USAGE: &str = "";

    pub fn stdio(_: Option<(String, Option<String>)>) -> Result<u8, String> {
        Err("Lattice's MCP host is macOS and Linux only.".to_string())
    }

    pub fn tools() -> Result<u8, String> {
        stdio(None)
    }

    pub fn call(_: &str, _: Option<&str>) -> Result<u8, String> {
        stdio(None)
    }
}

#[cfg(unix)]
mod cli {
    use std::{
        io::{BufRead, BufReader, Lines, Write},
        os::unix::net::UnixStream,
        path::Path,
        time::{Duration, Instant},
    };

    use serde_json::{Value, json};

    use super::session::{self, SessionFile};

    pub const USAGE: &str = "usage:\n  lattice-mcp-bridge                   serve MCP on stdio\n  lattice-mcp-bridge tools             list the tools\n  lattice-mcp-bridge call <tool> [json]  run one tool\n";

    /// How long a start waits for Lattice to be running.
    const WAIT: Duration = Duration::from_secs(10);

    /// One connection to the host, past its handshake.
    struct Link {
        write: UnixStream,
        read: Lines<BufReader<UnixStream>>,
        token: String,
    }

    impl Link {
        fn open(socket: &Path, token: &str) -> Result<Self, String> {
            let stream = UnixStream::connect(socket).map_err(|error| {
                format!(
                    "Lattice is not running with the MCP host on ({}): {error}",
                    socket.display()
                )
            })?;
            let answer = stream.try_clone().map_err(|error| error.to_string())?;
            let mut link = Self {
                write: stream,
                read: BufReader::new(answer).lines(),
                token: token.to_string(),
            };
            link.send(&json!({ "lattice": "hello", "token": token }).to_string())
                .map_err(|_| "Lattice closed the session.".to_string())?;
            let ready = link
                .read
                .next()
                .transpose()
                .map_err(|error| error.to_string())?
                .unwrap_or_default();
            let ready: Option<Value> = serde_json::from_str(&ready).ok();
            if ready.as_ref().and_then(|ready| ready["lattice"].as_str()) != Some("ready") {
                return Err("Lattice refused the session.".to_string());
            }
            Ok(link)
        }

        fn send(&mut self, line: &str) -> Result<(), ()> {
            writeln!(self.write, "{line}").map_err(|_| ())?;
            self.write.flush().map_err(|_| ())
        }

        /// Send a message; when it takes an answer, the line that comes back.
        /// `Err` means the connection is gone.
        fn exchange(&mut self, line: &str, expects_reply: bool) -> Result<Option<String>, ()> {
            self.send(line)?;
            if !expects_reply {
                return Ok(None);
            }
            match self.read.next() {
                Some(Ok(reply)) => Ok(Some(reply)),
                _ => Err(()),
            }
        }
    }

    /// The session to connect to now, waiting a little for a host that is
    /// still starting; `not` is a token already tried, which a restart
    /// replaces.
    fn session_now(not: Option<&str>) -> Result<SessionFile, String> {
        let until = Instant::now() + WAIT;
        loop {
            match session::find() {
                Ok(found) if Some(found.token.as_str()) != not => return Ok(found),
                Ok(_) if Instant::now() >= until => {
                    return Err("Lattice disconnected this program.".to_string());
                }
                Err(error) if Instant::now() >= until => return Err(error),
                _ => std::thread::sleep(Duration::from_millis(200)),
            }
        }
    }

    fn connect(session: &SessionFile) -> Result<Link, String> {
        Link::open(&session.socket, &session.token)
    }

    /// The MCP server on stdio. `fixed` is a socket and token given on the
    /// command line, which ties the bridge to that one session.
    pub fn stdio(fixed: Option<(String, Option<String>)>) -> Result<u8, String> {
        let mut link = match &fixed {
            Some((socket, token)) => {
                let token = token.clone().unwrap_or_else(|| token_of(socket));
                Link::open(Path::new(socket), &token)?
            }
            None => connect(&session_now(None)?)?,
        };
        let mut initialize: Option<String> = None;
        let stdin = std::io::stdin();
        let mut out = std::io::stdout();
        for line in stdin.lock().lines() {
            let line = line.map_err(|error| error.to_string())?;
            if line.trim().is_empty() {
                continue;
            }
            let message: Value = match serde_json::from_str(&line) {
                Ok(message) => message,
                Err(error) => {
                    eprintln!("lattice-mcp-bridge: the client sent invalid JSON: {error}");
                    continue;
                }
            };
            if message["method"] == "initialize" {
                initialize = Some(line.clone());
            }
            // A notification (no `id`) takes no answer; waiting for one would
            // read the next answer into the wrong place.
            let expects_reply = message.get("id").is_some();
            let reply = match link.exchange(&line, expects_reply) {
                Ok(reply) => reply,
                Err(()) => {
                    if fixed.is_some() {
                        return Err("Lattice closed the session.".to_string());
                    }
                    // Lattice restarted: its new session has a new token. The
                    // same token again is this program cut off (Disconnect in
                    // the title bar), which is not undone behind the writer's
                    // back.
                    link = connect(&session_now(Some(&link.token))?)?;
                    if let Some(initialize) = &initialize
                        && message["method"] != "initialize"
                    {
                        let _ = link.exchange(initialize, true);
                        let _ = link.exchange(
                            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
                            false,
                        );
                    }
                    link.exchange(&line, expects_reply)
                        .map_err(|()| "Lattice closed the session.".to_string())?
                }
            };
            if let Some(reply) = reply {
                writeln!(out, "{reply}").map_err(|error| error.to_string())?;
                out.flush().map_err(|error| error.to_string())?;
            }
        }
        Ok(0)
    }

    /// The token a socket's name carries (`<token>.sock`).
    fn token_of(socket: &str) -> String {
        Path::new(socket)
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    /// A session of one request: initialize as this program, then ask.
    fn once(method: &str, params: Value) -> Result<Value, String> {
        let mut link = connect(&session_now(None)?)?;
        let lost = |()| "Lattice closed the session.".to_string();
        let hello = json!({
            "jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": {
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "lattice-mcp-bridge", "version": env!("CARGO_PKG_VERSION") },
            },
        });
        link.exchange(&hello.to_string(), true).map_err(lost)?;
        let request = json!({ "jsonrpc": "2.0", "id": 2, "method": method, "params": params });
        let reply = link
            .exchange(&request.to_string(), true)
            .map_err(lost)?
            .unwrap_or_default();
        let reply: Value = serde_json::from_str(&reply).map_err(|error| error.to_string())?;
        if let Some(error) = reply.get("error") {
            return Err(error["message"]
                .as_str()
                .unwrap_or("Lattice refused the call.")
                .to_string());
        }
        Ok(reply["result"].clone())
    }

    /// Every tool, with what it takes, as lines a person or an agent reads.
    pub fn tools() -> Result<u8, String> {
        let result = once("tools/list", json!({}))?;
        for tool in result["tools"].as_array().into_iter().flatten() {
            println!(
                "{} — {}",
                tool["name"].as_str().unwrap_or_default(),
                tool["description"].as_str().unwrap_or_default()
            );
            let required: Vec<&str> = tool["inputSchema"]["required"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect();
            if let Some(properties) = tool["inputSchema"]["properties"].as_object() {
                for (name, property) in properties {
                    println!(
                        "    {name} ({}{}): {}",
                        property["type"].as_str().unwrap_or("any"),
                        if required.contains(&name.as_str()) {
                            ", required"
                        } else {
                            ""
                        },
                        property["description"].as_str().unwrap_or_default()
                    );
                }
            }
        }
        Ok(0)
    }

    /// Run one tool; exit status 1 when Lattice refused the call.
    pub fn call(tool: &str, arguments: Option<&str>) -> Result<u8, String> {
        let arguments: Value = match arguments {
            Some(text) => serde_json::from_str(text)
                .map_err(|error| format!("The arguments are not JSON: {error}"))?,
            None => json!({}),
        };
        if !arguments.is_object() {
            return Err("The arguments must be a JSON object.".to_string());
        }
        let result = once(
            "tools/call",
            json!({ "name": tool, "arguments": arguments }),
        )?;
        let text = result["content"][0]["text"].as_str().unwrap_or_default();
        let refused = result["isError"].as_bool().unwrap_or(false);
        if refused {
            eprintln!("{text}");
        } else {
            println!("{text}");
        }
        Ok(u8::from(refused))
    }
}
