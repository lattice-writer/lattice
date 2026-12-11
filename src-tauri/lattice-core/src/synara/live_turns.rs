//! Whether a turn is still running on a project, asked of the agent service.
//!
//! The panel reports only the thread it shows, so a thread or project switch
//! leaves a running turn's end unreported. The bibliography turn guard
//! (`bib_turn_guard`) therefore ends on the service's own account of its
//! threads: the shell snapshot every Synara client reads over its WebSocket.

use super::SynaraRuntime;
use reqwest::Url;
use serde_json::{json, Value};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio_tungstenite::tungstenite::{self, Message};

const TIMEOUT: Duration = Duration::from_secs(15);
/// The protocol range the pinned Synara accepts (`wsCompatibility.ts`); a pin
/// that moves it answers the negotiation with its refusal.
const PROTOCOL: [(&str, &str); 3] = [
    ("x-synara-client-build", "lattice"),
    ("x-synara-protocol-epoch", "1"),
    ("x-synara-protocol-revision", "3"),
];

impl SynaraRuntime {
    /// Whether any thread of the project at `workspace` has a live turn or
    /// background work. A service that is not running has none.
    pub fn has_live_turn(&self, workspace: &Path) -> Result<bool, String> {
        let (origin, token) = {
            let mut running = self.running.lock().map_err(|_| "The agent service is busy.")?;
            let Some(current) = running.as_mut() else { return Ok(false) };
            if !matches!(current.child.try_wait(), Ok(None)) {
                return Ok(false);
            }
            (current.info.origin.clone(), current.info.auth_token.clone())
        };
        let Some(origin) = origin else { return Ok(false) };
        let snapshot = shell_snapshot(&origin, token.as_deref().unwrap_or_default())?;
        Ok(any_live(&snapshot, workspace))
    }
}

fn shell_snapshot(origin: &str, token: &str) -> Result<Value, String> {
    let failed =
        |error: &dyn std::fmt::Display| format!("Could not ask the agent service: {error}");
    let base = Url::parse(origin).map_err(|error| failed(&error))?;
    let mut negotiate = base.join("/ws/negotiate").map_err(|error| failed(&error))?;
    for (name, value) in PROTOCOL {
        // Negotiation asks for a range where the socket names the one revision.
        if name == "x-synara-protocol-revision" {
            negotiate.query_pairs_mut().append_pair("x-synara-protocol-min-revision", value);
            negotiate.query_pairs_mut().append_pair("x-synara-protocol-max-revision", value);
        } else {
            negotiate.query_pairs_mut().append_pair(name, value);
        }
    }
    let client = crate::http::loopback(TIMEOUT).build().map_err(|error| failed(&error))?;
    let negotiated: Value = (client.get(negotiate).send())
        .and_then(|response| response.error_for_status())
        .and_then(|response| response.json())
        .map_err(|error| failed(&error.without_url()))?;
    let instance = negotiated["serverInstanceId"].as_str().ok_or_else(|| failed(&negotiated))?;

    let mut url = base.join("/ws").map_err(|error| failed(&error))?;
    url.query_pairs_mut()
        .append_pair("token", token)
        .extend_pairs(PROTOCOL)
        .append_pair("x-synara-server-instance", instance);
    url.set_scheme("ws").map_err(|()| failed(&"not a web address"))?;
    let address = base.socket_addrs(|| None).map_err(|error| failed(&error))?;
    let address = address.first().ok_or_else(|| failed(&"no address"))?;
    let stream = TcpStream::connect_timeout(address, TIMEOUT).map_err(|error| failed(&error))?;
    stream.set_read_timeout(Some(TIMEOUT)).map_err(|error| failed(&error))?;
    stream.set_write_timeout(Some(TIMEOUT)).map_err(|error| failed(&error))?;
    let (mut socket, _) =
        tungstenite::client(url.as_str(), stream).map_err(|error| failed(&error))?;
    let request = json!({
        "_tag": "Request", "id": "1", "tag": "orchestration.getShellSnapshot",
        "payload": {}, "headers": [],
    });
    socket.send(Message::text(request.to_string())).map_err(|error| failed(&error))?;
    loop {
        let message = socket.read().map_err(|error| failed(&error))?;
        let Ok(text) = message.to_text() else { continue };
        let Ok(mut answer) = serde_json::from_str::<Value>(text) else { continue };
        if answer["_tag"] != "Exit" || answer["requestId"] != "1" {
            continue;
        }
        let _ = socket.close(None);
        if answer["exit"]["_tag"] != "Success" {
            return Err(failed(&"it refused the request"));
        }
        return Ok(answer["exit"]["value"].take());
    }
}

/// Whether a thread of the project at `workspace` can still write: its session
/// is working, background work is outstanding, or its newest turn has not
/// finished while a session could finish it.
fn any_live(snapshot: &Value, workspace: &Path) -> bool {
    let canonical =
        |path: &str| Path::new(path).canonicalize().unwrap_or_else(|_| PathBuf::from(path));
    let root = workspace.canonicalize().unwrap_or_else(|_| workspace.to_path_buf());
    let list = |name: &str| snapshot[name].as_array().cloned().unwrap_or_default();
    let projects = list("projects");
    list("threads").iter().any(|thread| {
        let status = thread["session"]["status"].as_str();
        let unfinished = thread["latestTurn"]["state"] == "running"
            && !matches!(status, Some("stopped" | "error" | "interrupted"));
        let live = matches!(status, Some("starting" | "running"))
            || thread["pendingBackgroundTaskCount"].as_u64().unwrap_or(0) > 0
            || unfinished;
        let project = (projects.iter())
            .find(|project| project["id"] == thread["projectId"])
            .and_then(|project| project["workspaceRoot"].as_str());
        let folders =
            [thread["worktreePath"].as_str(), thread["workingDirectory"].as_str(), project];
        live && folders.into_iter().flatten().any(|folder| canonical(folder) == root)
    })
}

#[cfg(test)]
#[path = "live_turns/tests.rs"]
mod tests;
