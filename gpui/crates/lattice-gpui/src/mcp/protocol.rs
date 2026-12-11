//! MCP over the socket: one JSON-RPC 2.0 message per line, as the Model
//! Context Protocol's stdio transport sends them.
//!
//! The server answers what a writing tool needs and nothing else:
//! `initialize`, `tools/list`, `tools/call`, `ping`, and the notifications a
//! client sends that take no answer. Every other method is a JSON-RPC error,
//! and a method this server does not implement with a registered tool is
//! never guessed at.
//!
//! A call that changes something does not run here: [`handle`] answers with
//! the [`Action`] the app performs, and the app's answer arrives later on the
//! same connection ([`Step::Effect`]). The protocol version Lattice speaks is
//! the one it was tested against, by an older MCP client whose transport is
//! the same.

use serde_json::{Value, json};

use super::tools::{self, Answer, Effect, World};

/// The protocol version this server speaks.
pub const PROTOCOL_VERSION: &str = "2024-11-05";

/// What one inbound message asks of the app.
#[derive(Debug, PartialEq)]
pub enum Step {
    /// A message that takes no answer: a notification.
    Nothing,
    /// The answer to send now.
    Reply(Value),
    /// The app performs `action`, then sends [`tool_result`] (or
    /// [`tool_error`]) under `id`.
    Effect {
        id: Value,
        tool: String,
        /// The path or document the call named, for the log.
        touched: Option<String>,
        effect: Effect,
    },
    /// The app performs a call on the interface config and answers under
    /// `id`.
    Interface {
        id: Value,
        tool: String,
        call: tools::interface::InterfaceCall,
    },
    /// The app performs a call on the panels an agent writes and answers
    /// under `id` once the panel has loaded.
    Panel {
        id: Value,
        tool: String,
        call: tools::panel::PanelCall,
    },
}

/// Answer one inbound message.
pub fn handle(world: &World, message: &Value) -> Step {
    let Some(object) = message.as_object() else {
        return Step::Reply(error(Value::Null, -32600, "Not a JSON-RPC message."));
    };
    let id = object.get("id").cloned();
    let method = object.get("method").and_then(Value::as_str);
    let Some(method) = method else {
        // A response from the client, or a message with no method at all:
        // nothing here asks Lattice anything.
        return match id {
            Some(id) => Step::Reply(error(id, -32600, "Not a JSON-RPC request.")),
            None => Step::Nothing,
        };
    };
    let Some(id) = id else {
        // Notifications (`notifications/initialized`, `notifications/cancelled`)
        // take no answer.
        return Step::Nothing;
    };
    let params = object.get("params").cloned().unwrap_or(Value::Null);
    match method {
        "initialize" => Step::Reply(response(id, initialize())),
        "ping" => Step::Reply(response(id, json!({}))),
        "tools/list" => Step::Reply(response(id, json!({ "tools": tools::listed() }))),
        "tools/call" => call(world, id, &params),
        other => Step::Reply(error(
            id,
            -32601,
            &format!("Lattice's MCP server has no method {other}."),
        )),
    }
}

/// The name a client gives itself in `initialize` (`clientInfo.name`), which
/// the title bar and the log call it by.
pub fn client_name(message: &Value) -> Option<String> {
    if message.get("method")?.as_str()? != "initialize" {
        return None;
    }
    let name = message
        .get("params")?
        .get("clientInfo")?
        .get("name")?
        .as_str()?;
    let name: String = name.chars().filter(|c| !c.is_control()).take(48).collect();
    let name = name.trim();
    (!name.is_empty()).then(|| name.to_string())
}

/// Read by outside agents in `initialize`. Without it they reach for their own
/// slide tools or write .pptx (measured on Claude Code: none used Open Slide).
/// Each rule after the first paragraph answers a deck that failed to load or
/// to lay out in that test: images imported from `figures/`, pages past 1080 px,
/// an absolutely positioned footer over the body, a figure wider than its column.
/// The DesignSystem and KaTeX paragraph covers what the model cannot know: with
/// the hint but without it 0 of 3 decks used KaTeX or the Design panel, with it 3 of 3.
pub const INSTRUCTIONS: &str = "In a Lattice project, a presentation is a native Open Slide deck: write slides/<deck-id>/index.tsx whose default export is a non-empty Page[] (satisfies Page[]), keep notes index-aligned with the pages, and use the 1920×1080 canvas and var(--osd-*) tokens. Do not write .pptx: Lattice does not author PowerPoint files.\n\nPut images in slides/<deck-id>/assets/ and import them from there; a deck cannot load files from elsewhere in the project, such as figures/.\n\nExport the deck's design as a literal `export const design: DesignSystem = { palette: { bg, text, accent }, fonts: { display, body }, typeScale: { hero, body }, radius }` from '@open-slide/core' and style with var(--osd-bg), var(--osd-text), var(--osd-accent), var(--osd-font-display), var(--osd-font-body) and var(--osd-radius), so the user can tune it in Open Slide's Design panel. Open Slide does not typeset LaTeX: render formulas with the bundled KaTeX (import katex from 'katex' and 'katex/dist/katex.min.css', then dangerouslySetInnerHTML={{ __html: katex.renderToString(String.raw`...`, { displayMode: true, throwOnError: false }) }}).\n\nEach page is exactly 1920×1080 px, clipped and never scrolled, so nothing is shrunk or wrapped for you. Plan the height before writing: title, body and footer must add up to less than 1080 px, with a margin of at least 60 px on every side. If a page holds more than about six short lines of text plus one figure or table, split it across more pages rather than let it overflow.\n\nLay each page out as one flex or grid container in normal flow. Do not position text absolutely: a footer or conclusion line placed with position: absolute lands on top of the body text once the body runs long. Give every column an explicit width, and size every image with an explicit width or height that fits inside its column (for example max-width: 100% and max-height: 100% with object-fit: contain). An image taller or wider than its column is clipped at the page edge and covers the neighbouring column.\n\nBefore finishing, check that the last element of each page ends above y = 1020 px and that no two blocks overlap.\n\nTo change Lattice's own window as the user asks (hide a button such as Git or history, remove the workspace switcher, recolor the Project tree), call interface_map for the places and their ids, then interface_change with those ids; the user takes each change back in Settings > Appearance > Interface, and interface_undo does too. Do not edit Lattice's settings files for this.\n\nTo add something of the user's own to Lattice, such as a panel on the left or a title bar button, call panel_create; its reply carries a picture and the page's console errors, and panel_update fixes what they show.\n\nLattice's user documentation (including .overleafignore, plugins, Web UI, bibcite and shortcuts) lives at https://lattice-writer.github.io/lattice/guide/ (Chinese: https://lattice-writer.github.io/lattice/guide/zh-CN/).";

pub fn initialize() -> Value {
    json!({
        "protocolVersion": PROTOCOL_VERSION,
        "instructions": INSTRUCTIONS,
        "capabilities": { "tools": { "listChanged": false } },
        "serverInfo": {
            "name": super::SERVER_NAME,
            "version": lattice_core::VERSION,
        },
    })
}

fn call(world: &World, id: Value, params: &Value) -> Step {
    let Some(name) = params.get("name").and_then(Value::as_str) else {
        return Step::Reply(error(id, -32602, "tools/call names no tool."));
    };
    let arguments = params.get("arguments").cloned().unwrap_or(json!({}));
    match tools::call(world, name, &arguments) {
        Ok(Answer::Value(value)) => Step::Reply(response(id, tool_result(&value))),
        Ok(Answer::Effect(effect)) => Step::Effect {
            id,
            tool: name.to_string(),
            touched: effect.action.touched().map(str::to_string),
            effect,
        },
        Ok(Answer::Interface(call)) => Step::Interface {
            id,
            tool: name.to_string(),
            call,
        },
        Ok(Answer::Panel(call)) => Step::Panel {
            id,
            tool: name.to_string(),
            call,
        },
        Err(reason) => Step::Reply(response(id, tool_error(&reason))),
    }
}

/// A tool's answer as MCP carries it: JSON text for a value, the text itself
/// for a file or a document, which is what a model reads best.
pub fn tool_result(value: &Value) -> Value {
    let text = match value {
        Value::String(text) => text.clone(),
        other => serde_json::to_string_pretty(other).unwrap_or_else(|_| other.to_string()),
    };
    json!({
        "content": [{ "type": "text", "text": text }],
        "isError": false,
    })
}

/// A tool's answer with a picture beside it: `png` is base64.
pub fn tool_result_with_image(value: &Value, png: &str) -> Value {
    let mut result = tool_result(value);
    if let Some(content) = result["content"].as_array_mut() {
        content.push(json!({ "type": "image", "data": png, "mimeType": "image/png" }));
    }
    result
}

/// A refused call. MCP keeps execution errors in the result, so the model
/// reads why it failed and can try another way.
pub fn tool_error(reason: &str) -> Value {
    json!({
        "content": [{ "type": "text", "text": reason }],
        "isError": true,
    })
}

pub fn response(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

/// The answer to a request that ran past the wait: an error under the
/// request's own id, so a CLI waiting on a line hears back instead of hanging
/// on one that never comes. A notification, which nobody waits on, gets none.
pub fn timeout(message: &Value) -> Option<Value> {
    let id = message.get("id")?.clone();
    Some(error(
        id,
        -32603,
        "Lattice did not answer this request in time.",
    ))
}

pub fn error(id: Value, code: i64, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": code, "message": message },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp::{
        tools::{Action, Survey},
        world::{ProjectView, WindowView},
    };

    fn request(method: &str, params: Value) -> Value {
        json!({ "jsonrpc": "2.0", "id": 7, "method": method, "params": params })
    }

    #[test]
    fn the_handshake_advertises_tools_and_the_protocol_version() {
        let Step::Reply(reply) = handle(
            &World::default(),
            &request("initialize", json!({ "protocolVersion": PROTOCOL_VERSION })),
        ) else {
            panic!("initialize is answered at once");
        };
        assert_eq!(reply["id"], 7);
        assert_eq!(reply["result"]["protocolVersion"], PROTOCOL_VERSION);
        assert_eq!(reply["result"]["serverInfo"]["name"], "lattice");
        // LATT-143: outside agents only make Open Slide decks when told how.
        let hint = reply["result"]["instructions"].as_str().unwrap();
        assert_eq!(hint, INSTRUCTIONS);
        assert!(hint.contains("slides/<deck-id>/index.tsx") && hint.contains("assets/"));
        assert!(hint.contains("DesignSystem") && hint.contains("katex.renderToString"));
        assert_eq!(
            reply["result"]["capabilities"]["tools"]["listChanged"],
            false
        );
    }

    #[test]
    fn listing_names_every_tool_with_a_schema() {
        let Step::Reply(reply) = handle(&World::default(), &request("tools/list", json!({})))
        else {
            panic!("tools/list is answered at once");
        };
        let listed = reply["result"]["tools"].as_array().unwrap();
        let names: Vec<&str> = listed
            .iter()
            .filter_map(|tool| tool["name"].as_str())
            .collect();
        for expected in [
            "list_open",
            "read_file",
            "read_document",
            "read_selection",
            "list_annotations",
            "compile_status",
            "pdf_position",
            "search_literature",
            "cite",
            "upgrade_bibliography",
            "write_file",
            "create_document",
            "edit_document",
            "reveal",
        ] {
            assert!(names.contains(&expected), "{expected} is not listed");
        }
        for tool in listed {
            assert_eq!(tool["inputSchema"]["type"], "object", "{tool}");
        }
    }

    #[test]
    fn a_call_that_reads_is_answered_and_one_that_writes_is_left_to_the_app() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("main.tex"), "hi").unwrap();
        let survey = World {
            windows: vec![WindowView {
                id: 3,
                projects: vec![ProjectView {
                    name: "p".into(),
                    root: dir.path().to_path_buf(),
                    live: Some(Survey::default()),
                }],
                shown: Some(0),
            }],
        };
        let Step::Reply(read) = handle(
            &survey,
            &request(
                "tools/call",
                json!({ "name": "read_file", "arguments": { "path": "main.tex" } }),
            ),
        ) else {
            panic!("a read is answered at once");
        };
        assert_eq!(read["result"]["content"][0]["text"], "hi");
        assert_eq!(read["result"]["isError"], false);

        let Step::Effect {
            id,
            tool,
            touched,
            effect,
        } = handle(
            &survey,
            &request(
                "tools/call",
                json!({
                    "name": "write_file",
                    "arguments": { "path": "chapters/a.tex", "content": "a" }
                }),
            ),
        )
        else {
            panic!("a write is the app's");
        };
        assert_eq!(id, 7);
        assert_eq!(tool, "write_file");
        assert_eq!(touched.as_deref(), Some("chapters/a.tex"));
        assert_eq!(effect.site.window, 3);
        assert!(matches!(effect.action, Action::WriteFile { .. }));
    }

    #[test]
    fn a_refused_call_is_an_error_result_the_model_can_read() {
        let Step::Reply(reply) = handle(
            &World::default(),
            &request(
                "tools/call",
                json!({ "name": "read_file", "arguments": { "path": "../x.tex" } }),
            ),
        ) else {
            panic!("a refusal is answered at once");
        };
        assert_eq!(reply["result"]["isError"], true);
        assert!(
            reply["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("No project")
        );
        let Step::Reply(unknown) = handle(&World::default(), &request("resources/list", json!({})))
        else {
            panic!("an unknown method is answered");
        };
        assert_eq!(unknown["error"]["code"], -32601);
    }

    #[test]
    fn a_client_is_named_by_what_it_says_in_initialize() {
        let init = |info: Value| request("initialize", json!({ "clientInfo": info }));
        assert_eq!(
            client_name(&init(json!({ "name": "claude-code", "version": "2.1" }))),
            Some("claude-code".into())
        );
        // A name is one line the title bar can show.
        assert_eq!(
            client_name(&init(json!({ "name": "  evil\nname\u{7} " }))),
            Some("evilname".into())
        );
        assert_eq!(
            client_name(&init(json!({ "name": "x".repeat(200) })))
                .unwrap()
                .len(),
            48
        );
        assert_eq!(client_name(&init(json!({}))), None);
        assert_eq!(client_name(&request("tools/list", json!({}))), None);
    }

    #[test]
    fn notifications_take_no_answer() {
        let ping = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
        assert_eq!(handle(&World::default(), &ping), Step::Nothing);
        assert_eq!(
            handle(&World::default(), &json!(["not an object"])),
            Step::Reply(json!({
                "jsonrpc": "2.0",
                "id": null,
                "error": { "code": -32600, "message": "Not a JSON-RPC message." },
            }))
        );
    }
}
