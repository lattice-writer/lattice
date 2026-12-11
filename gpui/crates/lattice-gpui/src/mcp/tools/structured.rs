//! `create_document` and `edit_document`: the Agent panel's board and table
//! tools, offered to an outside agent.
//!
//! This only checks a call and names what it asks of the window; the
//! window runs it through the code the panel uses (`shell/mcp_host/
//! documents.rs`), so a board or sheet an outside agent makes is the one the
//! panel makes, with the same actions, arguments and error messages.

use serde_json::{Value, json};

use super::{Action, Answer, Effect, World, live, string_arg};
use crate::structured::StructuredKind;

/// The actions of the panel's canvas tools on a board and its range tools on
/// a sheet.
const BOARD_ACTIONS: [&str; 4] = ["list", "create", "update", "delete"];
const SHEET_ACTIONS: [&str; 2] = ["read", "batch_update"];

/// `path` as the window will see it, when it is a board or sheet of the
/// project on screen: one that stays inside the folder and is not a
/// bibliography or under `.research`.
fn target<'a>(
    world: &'a World,
    arguments: &Value,
    tool: &str,
) -> Result<(super::Target<'a>, String, StructuredKind), String> {
    let path = string_arg(arguments, "path", tool)?;
    let relative = path.replace('\\', "/");
    let kind = match StructuredKind::of(&relative) {
        Some(kind @ (StructuredKind::Board | StructuredKind::Sheet)) => kind,
        _ => {
            return Err(format!(
                "{path} is not a board (.excalidraw) or table (.lattice-sheet)."
            ));
        }
    };
    let (target, _) = live(world, arguments)?;
    lattice_core::project::writable_path(&target.project.root, &relative)?;
    Ok((target, relative, kind))
}

pub(super) fn create_document(world: &World, arguments: &Value) -> Result<Answer, String> {
    let (target, relative, _) = target(world, arguments, "create_document")?;
    if target.project.root.join(&relative).exists() {
        return Err(format!(
            "{relative} already exists; change it with edit_document."
        ));
    }
    Ok(Answer::Effect(Effect {
        site: target.site(),
        action: Action::CreateDocument { path: relative },
    }))
}

pub(super) fn edit_document(world: &World, arguments: &Value) -> Result<Answer, String> {
    let (target, relative, kind) = target(world, arguments, "edit_document")?;
    let action = string_arg(arguments, "action", "edit_document")?;
    let allowed = match kind {
        StructuredKind::Board => &BOARD_ACTIONS[..],
        _ => &SHEET_ACTIONS[..],
    };
    if !allowed.contains(&action) {
        return Err(format!(
            "{relative} takes the actions {}.",
            allowed.join(", ")
        ));
    }
    let args = arguments.get("args").cloned().unwrap_or_else(|| json!({}));
    if !args.is_object() {
        return Err("edit_document needs `args` to be an object.".into());
    }
    if !target.project.root.join(&relative).is_file() {
        return Err(format!(
            "{relative} does not exist; make it with create_document."
        ));
    }
    Ok(Answer::Effect(Effect {
        site: target.site(),
        action: Action::DocumentTool {
            path: relative,
            action: action.to_string(),
            args,
        },
    }))
}
