//! The interface tools' side in the app: what an agent reads of the
//! interface map and how its change is applied, the same calls Settings
//! makes, so the change is in the history under the agent's name and the
//! writer takes it back from Settings > Appearance > Interface.
//!
//! The call arrives already validated against the map's ids
//! (`mcp::tools::interface`); this applies it all at once or not at all, and
//! answers in words an agent can check its work against.

use gpui::App;
use lattice_settings::interface::{
    ANCHORS, Actor, Delta, Entry, Kind, REGIONS, RegionColor, Setting, color_target, hex,
    hide_target,
};
use serde_json::{Value, json};

use super::{describe_delta, model, name_of, session_default};
use crate::mcp::tools::interface::{ColorEdit, InterfaceCall, Patch};

/// How many of the latest changes the map lists.
const RECENT: usize = 8;

fn place(kind: Kind) -> &'static str {
    match kind {
        Kind::Titlebar => "title bar",
        Kind::StatusBar => "editor status bar",
        Kind::PanelButton => "panel header",
        Kind::Region => "region",
        Kind::WayBack => "way back",
    }
}

fn shown(color: Option<u32>) -> Value {
    color.map_or(Value::Null, |rgb| json!(hex(rgb)))
}

fn entry_value(entry: &Entry) -> Value {
    json!({
        "change": entry.id,
        "by": entry.by.tag(),
        "undone": entry.reverted,
        "did": entry.deltas.iter().map(describe_delta).collect::<Vec<_>>(),
    })
}

/// Every anchor as it is, the regions' colors, and the latest changes.
pub fn map(cx: &App) -> Value {
    let interface = model(cx);
    let places: Vec<Value> = ANCHORS
        .iter()
        .filter(|anchor| anchor.kind != Kind::Region)
        .map(|anchor| {
            json!({
                "id": anchor.id,
                "name": name_of(anchor.id),
                "where": place(anchor.kind),
                "hidden": interface.hidden(anchor.id),
                "protected": !anchor.may_hide,
            })
        })
        .collect();
    let regions: Vec<Value> = REGIONS
        .iter()
        .map(|region| {
            let color = interface.color(region);
            json!({
                "id": region,
                "name": name_of(&format!("region.{region}")),
                "light": shown(color.light),
                "dark": shown(color.dark),
            })
        })
        .collect();
    let recent: Vec<Value> = interface
        .history
        .iter()
        .rev()
        .take(RECENT)
        .map(entry_value)
        .collect();
    let mut value = json!({
        "places": places,
        "regions": regions,
        "recent_changes": recent,
        "note": "Colors are #rrggbb; null is the theme's own. Protected places are never hidden.",
    });
    if session_default(cx) {
        value["warning"] = json!(
            "The writer is looking at the default interface for this session, so changes \
             are saved but do not show until they switch back (View > Default Interface for This Session)."
        );
    }
    value
}

fn merged(now: RegionColor, edit: &ColorEdit) -> RegionColor {
    let side = |was: Option<u32>, patch: Patch| match patch {
        Patch::Keep => was,
        Patch::Clear => None,
        Patch::Set(rgb) => Some(rgb),
    };
    RegionColor {
        light: side(now.light, edit.light),
        dark: side(now.dark, edit.dark),
    }
}

fn deltas_value(deltas: &[Delta]) -> Vec<String> {
    deltas.iter().map(describe_delta).collect()
}

fn answer_for(id: Option<u64>, verb: &str, cx: &App) -> Value {
    let Some(entry) = id.and_then(|id| model(cx).history.iter().find(|entry| entry.id == id))
    else {
        return json!({ "changed": false, "note": "Nothing was different, so nothing was changed." });
    };
    let mut value = json!({
        "changed": true,
        "change": entry.id,
        verb: deltas_value(&entry.deltas),
        "undo": "interface_undo takes it back; the writer can too, in Settings > Appearance > Interface.",
    });
    if session_default(cx) {
        value["warning"] = json!(
            "The writer is looking at the default interface for this session, so this does not show yet."
        );
    }
    value
}

/// Perform a call as the agent `by`.
pub fn run(call: InterfaceCall, by: &str, cx: &mut App) -> Result<Value, String> {
    if cx.try_global::<super::InterfaceState>().is_none() {
        return Err("This window keeps no interface config.".to_string());
    }
    let actor = Actor::Agent(by.to_string());
    match call {
        InterfaceCall::Map => Ok(map(cx)),
        InterfaceCall::Change { hide, show, colors } => {
            let mut edits: Vec<(String, Setting)> = Vec::new();
            edits.extend(
                hide.iter()
                    .map(|id| (hide_target(id), Setting::Hidden(true))),
            );
            edits.extend(
                show.iter()
                    .map(|id| (hide_target(id), Setting::Hidden(false))),
            );
            for edit in &colors {
                let color = merged(model(cx).color(&edit.region), edit);
                edits.push((color_target(&edit.region), Setting::Color(color)));
            }
            let id = super::edit(actor, edits, cx);
            Ok(answer_for(id, "did", cx))
        }
        InterfaceCall::Undo => match super::undo(cx) {
            Some(id) => {
                let mut value = answer_for(Some(id), "undid", cx);
                value["undo"] = json!("Taken back.");
                Ok(value)
            }
            None => Ok(json!({ "changed": false, "note": "There is no change to undo." })),
        },
        InterfaceCall::Reset => {
            let id = super::reset_all(actor, cx);
            Ok(answer_for(id, "did", cx))
        }
    }
}
