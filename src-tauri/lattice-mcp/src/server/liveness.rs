//! Whether a connection still has someone at its far end.
//!
//! A bridge started over SSH can outlive the connection that started it: it
//! waits on a standard input nothing will ever write to, and the host sees an
//! idle client. So the host asks, with MCP's `ping`, and drops a connection
//! that stops answering. Silence alone proves nothing, as a client need not
//! answer pings: only one that has answered before is ever dropped.
//!
//! The bridge includes this file by path, for the two lines of the wire it
//! shares with the host.

use std::time::Duration;

use serde_json::{Value, json};

/// How often the host asks an idle connection.
pub const PING_EVERY: Duration = Duration::from_secs(5 * 60);

/// How many pings in a row may go unanswered, so that a program that is paused
/// or a computer asleep for less than half an hour keeps its connection.
pub const UNANSWERED_LIMIT: u32 = 6;

const PING_ID: &str = "lattice-ping-";

/// What the host tells a bridge before it drops it for not answering, which,
/// unlike the writer's Disconnect, the bridge may undo on the client's next
/// message.
pub const DROPPED: &str = "notifications/lattice/unanswered";

pub fn ping(number: u64) -> Value {
    json!({ "jsonrpc": "2.0", "id": format!("{PING_ID}{number}"), "method": "ping" })
}

/// Whether `message` is a client's response to a [`ping`], a result or an
/// error alike: either takes someone to send it.
pub fn answers_ping(message: &Value) -> bool {
    message.get("method").is_none()
        && message["id"].as_str().is_some_and(|id| id.starts_with(PING_ID))
}

pub fn dropped() -> Value {
    json!({ "jsonrpc": "2.0", "method": DROPPED })
}

/// What a sweep does about one connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Beat {
    Ping,
    Drop,
    Wait,
}

/// One connection's standing, from its `notifications/initialized` on.
#[derive(Clone, Debug, Default)]
pub struct Pulse {
    /// It has answered a ping, so its silence means something.
    proven: bool,
    asked: bool,
    unanswered: u32,
    /// A request of its is being handled: its lines are not being read, so
    /// its answers cannot be seen.
    busy: bool,
}

impl Pulse {
    /// A line was read from the connection.
    pub fn heard(&mut self, ping_answer: bool) {
        self.proven |= ping_answer;
        self.unanswered = 0;
    }

    pub fn busy(&mut self, busy: bool) {
        self.busy = busy;
        self.unanswered = 0;
    }

    pub fn sweep(&mut self) -> Beat {
        if self.busy {
            return Beat::Wait;
        }
        if !self.proven {
            // Asked once: a client that does not answer is not asked again.
            return if std::mem::replace(&mut self.asked, true) { Beat::Wait } else { Beat::Ping };
        }
        if self.unanswered >= UNANSWERED_LIMIT {
            return Beat::Drop;
        }
        self.unanswered += 1;
        Beat::Ping
    }
}
