//! What `create_document` and `edit_document` do in the window
//! (`crate::mcp::tools::structured` decides what a call means): the board or
//! sheet is made and opened the way the Agent panel's `create_project_
//! document` does it, and the call goes to that open document as the panel's
//! canvas and spreadsheet tools do (`shell/agent_documents.rs`), so an outside
//! agent gets the panel's actions, arguments and error messages.

use std::{
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

use gpui::{App, Context, Task, Window};
use serde_json::{Value, json};

use crate::{history::review_mode::store as review_store, mcp::tools::Action, shell::Shell};

/// How long a call may wait for its document to open and answer.
const CALL_PATIENCE_MS: f64 = 60_000.;

fn expires_at() -> f64 {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0., |elapsed| elapsed.as_millis() as f64);
    now + CALL_PATIENCE_MS
}

/// The tool family of Synara's request envelope for a document `action`.
fn family(action: &str) -> &'static str {
    match action {
        "read" | "batch_update" => "spreadsheet",
        _ => "canvas",
    }
}

/// The panel's result envelope as a tool's answer: its result, or the
/// message that tells the agent what to fix.
fn unwrap(envelope: &Value) -> Result<Value, String> {
    if envelope.get("ok").and_then(Value::as_bool) == Some(true) {
        return Ok(envelope.get("result").cloned().unwrap_or(Value::Null));
    }
    Err(envelope
        .get("error")
        .and_then(|error| error.get("message"))
        .and_then(Value::as_str)
        .unwrap_or("Lattice's document tool failed.")
        .to_string())
}

/// Tell Track changes that `who`'s call is about to write `path`.
fn announce(root: &Path, path: &str, who: &str, cx: &mut App) -> u64 {
    review_store::store(cx).update(cx, |store, _| store.expect(root, path, None, who))
}

fn answered(ticket: u64, wrote: bool, cx: &mut App) {
    review_store::store(cx).update(cx, |store, cx| store.expect_ended(ticket, wrote, cx));
}

impl Shell {
    /// Run a [`Action::CreateDocument`] or [`Action::DocumentTool`] for the
    /// project at `root`, which this window must be showing.
    pub(crate) fn mcp_document(
        &mut self,
        root: &Path,
        action: Action,
        who: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<Result<Value, String>> {
        if let Err(error) = self.ensure_shows(root, cx) {
            return Task::ready(Err(error));
        }
        match action {
            Action::CreateDocument { path } => {
                let ticket = announce(root, &path, &who, cx);
                let created = self.create_document(path, expires_at(), window, cx);
                cx.spawn(async move |_, cx| {
                    let created = created.await;
                    cx.update(|cx| answered(ticket, created.is_ok(), cx));
                    let (created, _) = created?;
                    Ok(json!({ "created": created }))
                })
            }
            Action::DocumentTool { path, action, args } => {
                let mut args = args.as_object().cloned().unwrap_or_default();
                let expires = expires_at();
                // The range tools name their sheet in `args.path`; the canvas
                // tools work on the board that is open.
                if family(&action) == "spreadsheet" {
                    args.insert("path".into(), json!(path));
                }
                let request = json!({
                    "type": format!("synara:{}-tool-request", family(&action)),
                    "version": 1,
                    "id": "mcp",
                    "action": action,
                    "args": args,
                    "expiresAt": expires,
                });
                // A read announces no write.
                let writes = !action.contains("list") && !action.contains("read");
                let (root, name) = (root.to_path_buf(), path.clone());
                let opening = self.open_structured(root.clone(), path, expires, window, cx);
                cx.spawn(async move |_, cx| {
                    let document = opening.await?;
                    // Announced once the document is open: what others write
                    // while it opens is not this client's.
                    let ticket = writes.then(|| cx.update(|cx| announce(&root, &name, &who, cx)));
                    let answer =
                        document.update(cx, |document, cx| document.agent_tool(request, cx));
                    let outcome = answer
                        .await
                        .map_err(|_| "The document closed.".to_string())
                        .and_then(|answer| answer)
                        .and_then(|envelope| unwrap(&envelope));
                    if let Some(ticket) = ticket {
                        cx.update(|cx| answered(ticket, outcome.is_ok(), cx));
                    }
                    outcome
                })
            }
            _ => Task::ready(Err("That call is not a document call.".into())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_envelope_gives_the_panels_own_message() {
        let envelope = json!({ "ok": false, "error": { "code": "canvas_tool_failed", "message": "Canvas shape ids must be unique." } });
        assert_eq!(
            unwrap(&envelope),
            Err("Canvas shape ids must be unique.".into())
        );
        let envelope = json!({ "ok": true, "result": { "shapes": [] } });
        assert_eq!(unwrap(&envelope), Ok(json!({ "shapes": [] })));
    }

    #[test]
    fn each_action_goes_to_its_panel_tool_family() {
        for action in ["list", "create", "update", "delete"] {
            assert_eq!(family(action), "canvas");
        }
        for action in ["read", "batch_update"] {
            assert_eq!(family(action), "spreadsheet");
        }
    }
}
