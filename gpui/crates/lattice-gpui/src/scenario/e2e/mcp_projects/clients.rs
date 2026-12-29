//! The two ways the e2e reaches the MCP host as an outside client: a
//! connection on the host's own socket, and the stdio bridge a client
//! registers.

use std::{
    io::{BufRead, BufReader, Write},
    os::unix::net::UnixStream,
    path::Path,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    sync::{Arc, Mutex},
};

use anyhow::{Context as _, Result};
use serde_json::{Value, json};

/// One client of the host, past its handshake and `initialize`.
pub(in crate::scenario::e2e) struct Conn {
    write: UnixStream,
    read: BufReader<UnixStream>,
    next: u64,
}

pub(in crate::scenario::e2e) type Client = Arc<Mutex<Conn>>;

impl Conn {
    pub(in crate::scenario::e2e) fn open(socket: &Path, token: &str, name: &str) -> Result<Self> {
        let stream = UnixStream::connect(socket).context("connecting to the host's socket")?;
        let read = BufReader::new(stream.try_clone()?);
        let mut conn = Self {
            write: stream,
            read,
            next: 1,
        };
        conn.line(&json!({ "lattice": "hello", "token": token }))?;
        let ready: Value = serde_json::from_str(&conn.reply()?)?;
        anyhow::ensure!(ready["lattice"] == "ready", "the host refused: {ready}");
        conn.request(
            "initialize",
            json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": name, "version": "1" },
            }),
        )?;
        Ok(conn)
    }

    fn line(&mut self, message: &Value) -> Result<()> {
        writeln!(self.write, "{message}")?;
        self.write.flush()?;
        Ok(())
    }

    fn reply(&mut self) -> Result<String> {
        let mut line = String::new();
        let read = self.read.read_line(&mut line)?;
        anyhow::ensure!(read > 0, "the host closed the connection");
        Ok(line)
    }

    fn request(&mut self, method: &str, params: Value) -> Result<Value> {
        let id = self.next;
        self.next += 1;
        self.line(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))?;
        answer(|| self.reply())
    }

    /// A tool call's answer: whether it was refused, and its text as JSON
    /// when it is.
    pub(in crate::scenario::e2e) fn tool(
        &mut self,
        tool: &str,
        arguments: &Value,
    ) -> Result<(bool, Value)> {
        let reply = self.request(
            "tools/call",
            json!({ "name": tool, "arguments": arguments }),
        )?;
        let result = &reply["result"];
        let text = result["content"][0]["text"].as_str().unwrap_or_default();
        Ok((
            result["isError"].as_bool().unwrap_or(true),
            serde_json::from_str(text).unwrap_or_else(|_| json!(text)),
        ))
    }
}

/// The next line that is not the host asking whether the client is still
/// there, which it may do ahead of any answer.
fn answer(mut line: impl FnMut() -> Result<String>) -> Result<Value> {
    loop {
        let message: Value = serde_json::from_str(&line()?)?;
        if message["method"] != "ping" {
            return Ok(message);
        }
    }
}

/// The bridge on stdio, as a client registers it with no argument.
pub(super) struct Bridge {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl Bridge {
    pub(super) fn start(path: &Path) -> Result<Self> {
        let mut child = Command::new(path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .with_context(|| format!("starting {}", path.display()))?;
        let stdin = child.stdin.take().context("the bridge's stdin")?;
        let stdout = BufReader::new(child.stdout.take().context("the bridge's stdout")?);
        Ok(Self {
            child,
            stdin,
            stdout,
        })
    }

    pub(super) fn ask(&mut self, id: u64, method: &str, params: Value) -> Result<Value> {
        writeln!(
            self.stdin,
            "{}",
            json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })
        )?;
        self.stdin.flush()?;
        answer(|| {
            let mut line = String::new();
            anyhow::ensure!(self.stdout.read_line(&mut line)? > 0, "the bridge ended");
            Ok(line)
        })
    }
}

impl Drop for Bridge {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
