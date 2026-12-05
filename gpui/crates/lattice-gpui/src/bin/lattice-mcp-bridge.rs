//! `lattice-mcp-bridge <socket-path> [token]`: the tiny process a native CLI
//! launches to reach Lattice's workspace tools over MCP (lattice#1454).
//!
//! It carries bytes and nothing else: one JSON-RPC message per line from its
//! stdin to the app's Unix socket, and an answer back on stdout for every
//! message that has an `id`. The protocol, the tools and everything a call
//! does live in the app (`src/mcp*`), so the bridge cannot drift from it —
//! and it depends on nothing but std and this crate's own `serde_json`.
//!
//! Its first line is Lattice's session handshake, not an MCP message: the
//! token is the socket's name unless one is given, and the app refuses the
//! connection outright when it does not match. Setting a CLI up is
//! `claude mcp add lattice -- <this binary> <socket>`, which is the command
//! Settings › Agent › MCP's MCP host section shows.

use std::{env, path::Path, process::ExitCode};

#[cfg(unix)]
use std::io::{BufRead, BufReader, Write};

fn main() -> ExitCode {
    let mut args = env::args().skip(1);
    let Some(socket) = args.next() else {
        eprintln!("usage: lattice-mcp-bridge <socket-path> [token]");
        return ExitCode::from(2);
    };
    let token = args.next().unwrap_or_else(|| token_of(&socket));
    match run(&socket, &token) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("lattice-mcp-bridge: {error}");
            ExitCode::from(1)
        }
    }
}

/// The token a socket's name carries (`<token>.sock`).
fn token_of(socket: &str) -> String {
    Path::new(socket)
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default()
}

#[cfg(unix)]
fn run(socket: &str, token: &str) -> Result<(), String> {
    use std::os::unix::net::UnixStream;

    let stream = UnixStream::connect(socket).map_err(|error| {
        format!("Lattice is not running with the MCP host on ({socket}): {error}")
    })?;
    let answer = stream.try_clone().map_err(|error| error.to_string())?;
    let mut lines = BufReader::new(answer).lines();
    let mut socket = stream;
    writeln!(
        socket,
        "{}",
        serde_json::json!({ "lattice": "hello", "token": token })
    )
    .map_err(|error| error.to_string())?;
    socket.flush().map_err(|error| error.to_string())?;
    let ready = lines
        .next()
        .transpose()
        .map_err(|error| error.to_string())?
        .unwrap_or_default();
    if serde_json::from_str::<serde_json::Value>(&ready)
        .ok()
        .and_then(|ready| ready["lattice"].as_str().map(str::to_string))
        .as_deref()
        != Some("ready")
    {
        return Err(format!("Lattice refused the session: {ready}"));
    }

    let stdin = std::io::stdin();
    let mut out = std::io::stdout();
    for line in stdin.lock().lines() {
        let line = line.map_err(|error| error.to_string())?;
        if line.trim().is_empty() {
            continue;
        }
        let message: serde_json::Value = match serde_json::from_str(&line) {
            Ok(message) => message,
            Err(error) => {
                eprintln!("lattice-mcp-bridge: the client sent invalid JSON: {error}");
                continue;
            }
        };
        writeln!(socket, "{line}").map_err(|error| error.to_string())?;
        socket.flush().map_err(|error| error.to_string())?;
        // A notification (no `id`) takes no answer; waiting for one would
        // read the next answer into the wrong place.
        if message.get("id").is_none() {
            continue;
        }
        let Some(reply) = lines.next().transpose().map_err(|e| e.to_string())? else {
            return Err("Lattice closed the session.".to_string());
        };
        writeln!(out, "{reply}").map_err(|error| error.to_string())?;
        out.flush().map_err(|error| error.to_string())?;
    }
    Ok(())
}

#[cfg(not(unix))]
fn run(_socket: &str, _token: &str) -> Result<(), String> {
    Err("Lattice's MCP host is macOS and Linux only.".to_string())
}
