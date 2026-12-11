//! What the Agent's page asks of the window: its messages as the
//! [`SurfaceEvent`]s the panel's owner hears.

use serde_json::Value;

/// What the Agent asks of the window.
#[derive(Clone, Debug, PartialEq)]
pub enum SurfaceEvent {
    /// Open a project file the Agent named.
    OpenPath(String),
    /// Open the Git workspace, pinned to one turn's checkpoint diff when given.
    OpenReview(Option<TurnReview>),
    /// Open Settings on the Agent's providers, revealing a place on the
    /// page when one is named (`provider-binary-paths`).
    OpenProviderSettings(Option<String>),
    /// The selection the Agent was shown is spent.
    ClearSelection,
    /// The narrowest the Agent's panel can be with its composer intact.
    MinimumWidth(f32),
    /// The Git workspace's view tab was chosen.
    GitView(String),
    /// The Git workspace's close button.
    CloseGit,
    /// A canvas, spreadsheet or presentation tool call for the window's
    /// documents (`documents.rs`); answer with [`SynaraSurface::answer`].
    DocumentTool {
        id: u64,
        family: String,
        request: Value,
    },
    /// An annotation tool's call to record into the open round
    /// (`annotations.rs`); answered with [`SynaraSurface::answer`].
    AnnotationTool {
        id: u64,
        annotation: String,
        answer: crate::annotations::rounds::ToolAnswer,
    },
    /// The Agent creates a board or sheet at `path`.
    CreateDocument {
        id: u64,
        path: String,
        expires_at: f64,
    },
    /// The Agent's checkpoint history for the panel's thread
    /// (`checkpoints.rs`).
    History(crate::agent::checkpoints::Snapshot),
    /// The panel's turn as it now stands (`AgentDeckPresence`), `None` once
    /// no turn runs or waits.
    Turn(Option<Value>),
    /// A turn started: the writer asked the Agent something.
    TurnStarted,
    /// The writer let the Agent read another folder outside the project
    /// (\`read_folders.rs\`): the project reads its list again.
    ReadFoldersChanged,
    /// The Agent's light for its project's tab changed
    /// ([`SynaraSurface::light`]).
    Light,
    /// One of the project's notices was answered: bring the project forward,
    /// with the Agent shown.
    BringForward,
}

/// What a press in Settings › MCP's host section asks of the app. Only the
/// settings page draws that section (`mcp-host-section.tsx`, under Synara's
/// connections), so this is an event of its own, which the Settings dialog
/// hears and the Agent panel's owner never does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum McpHostAction {
    /// The switch, to the state it was pressed towards.
    Switch(bool),
    /// Copy this session's socket.
    CopySocket,
    /// Connect the agent with this id (`mcp/agents.rs`).
    Connect(String),
    /// Take Lattice out of the agent with this id.
    Remove(String),
    /// Connect every agent found on this computer.
    ConnectAll,
    /// Copy the path an agent that is not in the list takes as its command.
    CopyBridge,
    /// Copy the JSON entry that runs the bridge, for an agent whose config
    /// is JSON.
    CopyEntry,
    /// Look for agents again.
    Rescan,
    /// Show the log's folder.
    OpenLog,
}

/// A turn's checkpoint diff, reviewable after the working tree moved on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TurnReview {
    pub thread_id: String,
    pub turn_id: String,
    pub file_path: Option<String>,
}

/// What the page asks of the window, as the event its owner hears; `None`
/// for a message that asks nothing of it.
pub(super) fn surface_event(kind: &str, payload: &Value) -> Option<SurfaceEvent> {
    let text = |key: &str| {
        payload
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_string)
    };
    Some(match kind {
        "agent:open-path" => SurfaceEvent::OpenPath(text("path")?),
        "agent:open-review" => SurfaceEvent::OpenReview(match (text("threadId"), text("turnId")) {
            (Some(thread_id), Some(turn_id)) => Some(TurnReview {
                thread_id,
                turn_id,
                file_path: None,
            }),
            _ => None,
        }),
        "agent:open-settings" => SurfaceEvent::OpenProviderSettings(text("target")),
        "agent:clear-selection" => SurfaceEvent::ClearSelection,
        "agent:minimum-width" => {
            SurfaceEvent::MinimumWidth(payload.get("width").and_then(Value::as_f64)? as f32)
        }
        "agent:git-view" => SurfaceEvent::GitView(text("view")?),
        "agent:turn" => SurfaceEvent::Turn(
            payload
                .get("presence")
                .filter(|presence| presence.is_object())
                .cloned(),
        ),
        "agent:turn-started" => SurfaceEvent::TurnStarted,
        "agent:close-git" => SurfaceEvent::CloseGit,
        _ => return None,
    })
}

/// An `agent:mcp-host-action` message's press; `None` for one that names
/// nothing the section has.
pub(super) fn mcp_host_action(payload: &Value) -> Option<McpHostAction> {
    let text = |key: &str| payload.get(key).and_then(Value::as_str);
    Some(match text("kind")? {
        "switch" => McpHostAction::Switch(payload.get("on")?.as_bool()?),
        "copy" => match text("what")? {
            "socket" => McpHostAction::CopySocket,
            "bridge" => McpHostAction::CopyBridge,
            "entry" => McpHostAction::CopyEntry,
            _ => return None,
        },
        "connect" => McpHostAction::Connect(text("agent")?.to_string()),
        "remove" => McpHostAction::Remove(text("agent")?.to_string()),
        "connect-all" => McpHostAction::ConnectAll,
        "rescan" => McpHostAction::Rescan,
        "open-log" => McpHostAction::OpenLog,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// The page's messages as `src/agent` and `use-synara-host.ts` post them
    /// (`openProviderSettings(target)`, `{ target: target ?? null }`).
    #[test]
    fn provider_settings_carry_the_place_the_page_named() {
        assert_eq!(
            surface_event(
                "agent:open-settings",
                &json!({ "target": "provider-binary-paths" })
            ),
            Some(SurfaceEvent::OpenProviderSettings(Some(
                "provider-binary-paths".into()
            )))
        );
        assert_eq!(
            surface_event("agent:open-settings", &json!({ "target": null })),
            Some(SurfaceEvent::OpenProviderSettings(None))
        );
        assert_eq!(
            surface_event("agent:minimum-width", &json!({ "width": 312 })),
            Some(SurfaceEvent::MinimumWidth(312.))
        );
        assert_eq!(
            surface_event("agent:open-path", &json!({ "path": " " })),
            None
        );
        assert_eq!(surface_event("agent:history", &json!({})), None);
        assert_eq!(surface_event("agent:frame-message", &json!({})), None);
        assert_eq!(
            surface_event("agent:turn", &json!({ "presence": null })),
            Some(SurfaceEvent::Turn(None))
        );
        assert_eq!(
            surface_event("agent:turn", &json!({ "presence": { "state": "running" } })),
            Some(SurfaceEvent::Turn(Some(json!({ "state": "running" }))))
        );
    }

    /// The MCP host section's presses as `mcp-host-section.tsx` posts them
    /// (`McpHostAction`).
    #[test]
    fn mcp_host_presses_name_what_was_pressed() {
        let action = |payload| mcp_host_action(&payload);
        assert_eq!(
            action(json!({ "kind": "switch", "on": true })),
            Some(McpHostAction::Switch(true))
        );
        assert_eq!(
            action(json!({ "kind": "switch", "on": false })),
            Some(McpHostAction::Switch(false))
        );
        assert_eq!(
            action(json!({ "kind": "copy", "what": "socket" })),
            Some(McpHostAction::CopySocket)
        );
        assert_eq!(
            action(json!({ "kind": "copy", "what": "bridge" })),
            Some(McpHostAction::CopyBridge)
        );
        assert_eq!(
            action(json!({ "kind": "copy", "what": "entry" })),
            Some(McpHostAction::CopyEntry)
        );
        assert_eq!(
            action(json!({ "kind": "connect", "agent": "codex" })),
            Some(McpHostAction::Connect("codex".to_string()))
        );
        assert_eq!(
            action(json!({ "kind": "remove", "agent": "claude" })),
            Some(McpHostAction::Remove("claude".to_string()))
        );
        assert_eq!(
            action(json!({ "kind": "connect-all" })),
            Some(McpHostAction::ConnectAll)
        );
        assert_eq!(action(json!({ "kind": "connect" })), None);
        assert_eq!(
            action(json!({ "kind": "open-log" })),
            Some(McpHostAction::OpenLog)
        );
        // A switch press without its state, or a copy of something else,
        // asks nothing.
        assert_eq!(action(json!({ "kind": "switch" })), None);
        assert_eq!(action(json!({ "kind": "copy", "what": "token" })), None);
    }
}
