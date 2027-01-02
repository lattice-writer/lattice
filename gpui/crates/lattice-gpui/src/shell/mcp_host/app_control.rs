//! `app_map` and `app_change` performed: an outside agent reads the catalog
//! of settings and the interface map, and changes them, compiles or opens a
//! row of Settings. Everything a call names is checked before anything
//! changes, so one refusal refuses the whole call.

use std::{collections::HashMap, path::Path, time::Duration};

use futures::future::{Either, select};
use gpui::{AnyWindowHandle, App, AppContext as _, AsyncApp, Entity};
use lattice_settings::{
    Settings, SettingsTab,
    catalog::{self, Access, Installed, Item},
    interface::{
        ANCHORS, Actor, Anchor, Entry, Kind, REGIONS, RegionColor, Setting, color_target, hex,
        hide_target, may_hide, parse_hex, plugin_button_of,
    },
};
use serde_json::{Value, json};

use crate::{
    interface::{self, AgentChange, name_of},
    mcp::{
        tools::app::{AppCall, BuildOp, Change},
        world::{BuildState, Site},
    },
    shell::Shell,
};

/// How long `build: start` waits, under the socket's request timeout.
const BUILD_PATIENCE: Duration = Duration::from_secs(150);

/// How many of the latest changes the map lists, and of a build's problems.
const RECENT: usize = 8;
const PROBLEMS: usize = 30;

/// Settings whose value says nothing an agent should not read: a short
/// choice, shown though only the writer changes it.
const SHOWN_CHOICES: &[&str] = &[
    "terminal.startIn",
    "overleafSyncMode",
    "overleafSyncVia",
    "linkDestination",
];

pub(super) type Windows = HashMap<u64, (Entity<Shell>, AnyWindowHandle)>;

pub(super) struct Reply {
    pub value: Value,
    pub picture: Option<String>,
}

fn reply(value: Value) -> Reply {
    Reply {
        value,
        picture: None,
    }
}

/// Perform a call as the agent `by`.
pub(super) async fn run(
    call: AppCall,
    by: String,
    windows: Windows,
    cx: &mut AsyncApp,
) -> Result<Reply, String> {
    match call {
        AppCall::Map { area, site } => {
            let shell = site
                .as_ref()
                .and_then(|site| windows.get(&site.window))
                .map(|(shell, _)| shell.clone());
            cx.update(|cx| map(area.as_deref(), site.as_ref(), shell.as_ref(), cx))
                .map(|text| reply(Value::String(text)))
        }
        AppCall::Change { change, site } => perform(change, site, by, windows, cx).await,
    }
}

fn installed(cx: &App) -> Installed {
    let mut fonts = cx.text_system().all_font_names();
    fonts.extend(crate::settings::builtin_faces().map(str::to_string));
    Installed {
        fonts,
        themes: crate::settings::theme_store()
            .list()
            .into_iter()
            .map(|theme| theme.id)
            .collect(),
    }
}

/// What Settings calls the row, where it has one.
fn row_name(row: Option<&str>) -> Option<String> {
    let row = row?;
    crate::settings::search::entries(true, None)
        .into_iter()
        .find(|entry| entry.id == Some(row))
        .map(|entry| format!("{} › {}", entry.place, entry.label))
}

/// A value only the writer changes, without what it holds.
fn locked_value(settings: &Settings, id: &str) -> String {
    match catalog::value(settings, id) {
        // Kept in the keychain, which this does not open.
        Value::Null => "not read here".to_string(),
        value @ (Value::Bool(_) | Value::Number(_)) => value.to_string(),
        value @ Value::String(_) if SHOWN_CHOICES.contains(&id) => value.to_string(),
        Value::String(text) if text.is_empty() => "not set".to_string(),
        Value::Array(items) if items.is_empty() => "not set".to_string(),
        Value::Object(fields) if fields.is_empty() => "not set".to_string(),
        _ => "set".to_string(),
    }
}

fn item_line(item: &Item, root: Option<&Path>, installed: &Installed, cx: &App) -> String {
    let settings = crate::settings::saved(cx);
    let name = row_name(item.row).unwrap_or_else(|| item.id.to_string());
    let project = |id: &str| match root {
        Some(root) => {
            interface::project_value(root, id).map_or_else(|error| error, |value| value.to_string())
        }
        None => "no project open".to_string(),
    };
    let (value, takes, who) = match item.access {
        Access::Agent(accepts) => (
            if item.in_project() {
                project(item.id)
            } else {
                catalog::value(&settings, item.id).to_string()
            },
            format!(" [{}]", catalog::describe(accepts, installed)),
            "agent",
        ),
        Access::User => (
            if item.in_project() {
                project(item.id)
            } else {
                locked_value(&settings, item.id)
            },
            String::new(),
            "user",
        ),
    };
    format!("{} — {name}: {value}{takes} ({who})", item.id)
}

fn side(color: Option<u32>) -> String {
    color.map_or_else(|| "default".to_string(), hex)
}

fn place_line(anchor: &Anchor, cx: &App) -> String {
    let id = anchor.id;
    let name = name_of(id);
    if !anchor.may_hide {
        return format!("{id} — {name}: always shown (user)");
    }
    let now = if interface::model(cx).hidden(id) {
        "hidden"
    } else {
        "shown"
    };
    format!("{id} — {name}: {now} [shown | hidden | default] (agent)")
}

fn interface_lines(cx: &App) -> Vec<String> {
    let mut lines: Vec<String> = ANCHORS
        .iter()
        .filter(|anchor| anchor.kind != Kind::Region)
        .map(|anchor| place_line(anchor, cx))
        .collect();
    for region in REGIONS {
        let color = interface::model(cx).color(region);
        let name = name_of(&format!("region.{region}"));
        for (appearance, value) in [("light", color.light), ("dark", color.dark)] {
            lines.push(format!(
                "region.{region}.{appearance} — {name}: {} [#rrggbb | default] (agent)",
                side(value)
            ));
        }
    }
    lines.push("interface — every place and color above [default] (agent)".to_string());
    if interface::session_default(cx) {
        lines.push(
            "Note: this session shows the default interface, so changes here do not show yet."
                .to_string(),
        );
    }
    lines
}

/// What a change did, in the ids an agent uses.
fn did(entry: &Entry) -> Vec<String> {
    entry
        .deltas
        .iter()
        .map(interface::describe_delta)
        .chain(
            entry
                .settings
                .iter()
                .map(|delta| format!("{}: {} → {}", delta.id, delta.before, delta.after)),
        )
        .collect()
}

fn build_value(shell: &Entity<Shell>, cx: &App) -> Value {
    let build = shell.read(cx).mcp_build(cx);
    let mut problems = build.diagnostics;
    // Errors first, so the cap drops warnings.
    problems.sort_by_key(|problem| match problem.severity {
        "error" => 0,
        "warning" => 1,
        _ => 2,
    });
    let more = problems.len().saturating_sub(PROBLEMS);
    let problems: Vec<Value> = problems
        .into_iter()
        .take(PROBLEMS)
        .map(|problem| {
            json!({
                "file": problem.file,
                "line": problem.line,
                "severity": problem.severity,
                "message": problem.message,
            })
        })
        .collect();
    let state = match build.state {
        BuildState::Running => "running",
        BuildState::Succeeded => "succeeded",
        BuildState::Failed => "failed",
        BuildState::Idle => "not built",
    };
    let mut value = json!({
        "state": state,
        "rootDocument": build.root_document,
        "diagnostics": problems,
    });
    if more > 0 {
        value["moreDiagnostics"] = json!(more);
    }
    value
}

fn map(
    area: Option<&str>,
    site: Option<&Site>,
    shell: Option<&Entity<Shell>>,
    cx: &App,
) -> Result<String, String> {
    if cx.try_global::<interface::InterfaceState>().is_none() {
        return Err("This window keeps no interface config.".to_string());
    }
    let Some(area) = area else {
        let mut lines = vec![format!(
            "Areas: {}, interface.",
            catalog::areas().join(", ")
        )];
        lines.extend(
            interface::model(cx)
                .history
                .iter()
                .rev()
                .take(RECENT)
                .map(|entry| {
                    format!(
                        "Change {} by {}{}: {}",
                        entry.id,
                        entry.by.tag(),
                        if entry.reverted { " (undone)" } else { "" },
                        did(entry).join("; ")
                    )
                }),
        );
        if let Some(shell) = shell {
            lines.push(format!("Last compile: {}", build_value(shell, cx)));
        }
        return Ok(lines.join("\n"));
    };
    if area == "interface" {
        return Ok(interface_lines(cx).join("\n"));
    }
    if !catalog::areas().contains(&area) {
        return Err(format!(
            "No area {area:?}: {}, interface.",
            catalog::areas().join(", ")
        ));
    }
    let installed = installed(cx);
    let root = site.map(|site| site.root.as_path());
    Ok(catalog::ITEMS
        .iter()
        .filter(|item| item.area == area)
        .map(|item| item_line(item, root, &installed, cx))
        .collect::<Vec<_>>()
        .join("\n"))
}

/// Whether `id` is the interface map's, not the settings catalog's.
fn in_interface(id: &str) -> bool {
    id == "interface"
        || id.starts_with("region.")
        || plugin_button_of(id).is_some()
        || ANCHORS.iter().any(|anchor| anchor.id == id)
}

/// The interface edits `set` asks for, and why any of them is refused.
fn interface_edits(set: &[(String, Value)], cx: &App) -> (Vec<(String, Setting)>, Vec<String>) {
    let model = interface::model(cx);
    let mut edits: Vec<(String, Setting)> = Vec::new();
    let mut colors: Vec<(&str, RegionColor)> = Vec::new();
    let mut refused = Vec::new();
    // Everything back first, so a place or color set beside it wins.
    for (id, value) in set.iter().filter(|(id, _)| id == "interface") {
        if value.as_str() == Some(catalog::DEFAULT) {
            edits.extend(model.non_default());
        } else {
            refused.push(format!("{id}: takes \"default\""));
        }
    }
    for (id, value) in set
        .iter()
        .filter(|(id, _)| id != "interface" && in_interface(id))
    {
        let text = value.as_str();
        if let Some(rest) = id.strip_prefix("region.") {
            let region = rest.split_once('.').and_then(|(region, appearance)| {
                let region = REGIONS.iter().find(|known| **known == region)?;
                matches!(appearance, "light" | "dark").then_some((*region, appearance))
            });
            let Some((region, appearance)) = region else {
                refused.push(format!("{id}: no such color; app_map lists them"));
                continue;
            };
            let color = match text {
                Some(catalog::DEFAULT) => None,
                Some(text) => match parse_hex(text) {
                    Some(rgb) => Some(rgb),
                    None => {
                        refused.push(format!("{id}: takes #rrggbb or \"default\""));
                        continue;
                    }
                },
                None => {
                    refused.push(format!("{id}: takes #rrggbb or \"default\""));
                    continue;
                }
            };
            let at = match colors.iter().position(|(known, _)| *known == region) {
                Some(at) => at,
                None => {
                    colors.push((region, model.color(region)));
                    colors.len() - 1
                }
            };
            match appearance {
                "light" => colors[at].1.light = color,
                _ => colors[at].1.dark = color,
            }
            continue;
        }
        let by_default = ANCHORS
            .iter()
            .any(|anchor| anchor.id == id && anchor.default_hidden);
        let hidden = match text {
            Some("hidden") => true,
            Some("shown") => false,
            Some(catalog::DEFAULT) => by_default,
            _ => {
                refused.push(format!("{id}: takes shown, hidden or default"));
                continue;
            }
        };
        if hidden && !may_hide(id) {
            refused.push(format!("{id}: always shown, so the user keeps a way back"));
            continue;
        }
        edits.push((hide_target(id), Setting::Hidden(hidden)));
    }
    edits.extend(
        colors
            .into_iter()
            .map(|(region, color)| (color_target(region), Setting::Color(color))),
    );
    (edits, refused)
}

/// Where Settings shows `id`: its page and row.
fn settings_row(id: &str) -> Result<(SettingsTab, &'static str), String> {
    if in_interface(id) {
        let row = if id.starts_with("region.") {
            "interface-colors"
        } else {
            "interface-places"
        };
        return Ok((SettingsTab::Appearance, row));
    }
    let item =
        catalog::item(id).ok_or_else(|| format!("{id}: no such item; app_map lists them"))?;
    let row = item
        .row
        .ok_or_else(|| format!("{id}: Settings has no row for it"))?;
    crate::settings::search::entries(true, None)
        .into_iter()
        .find(|entry| entry.id == Some(row))
        .map(|entry| (entry.tab, row))
        .ok_or_else(|| format!("{id}: Settings has no row for it on this computer"))
}

/// The window showing the site's project in front, which a compile and the
/// project's settings need.
fn front<'a>(
    site: Option<&Site>,
    windows: &'a Windows,
    cx: &mut AsyncApp,
) -> Result<&'a (Entity<Shell>, AnyWindowHandle), String> {
    let site = site.ok_or("No project is open; call open_project first.")?;
    let view = windows.get(&site.window).ok_or("That window is gone.")?;
    let root = cx.update(|cx| view.0.read(cx).root(cx));
    if root.as_deref() != Some(site.root.as_path()) {
        return Err(
            "That project is in a background tab; call open_project to bring it to the front."
                .to_string(),
        );
    }
    Ok(view)
}

async fn perform(
    change: Change,
    site: Option<Site>,
    by: String,
    windows: Windows,
    cx: &mut AsyncApp,
) -> Result<Reply, String> {
    let view = front(site.as_ref(), &windows, cx);
    let opened = match &change.open {
        Some(id) => Some((id.clone(), settings_row(id)?)),
        None => None,
    };
    // The window Settings opens in.
    let window = site
        .as_ref()
        .and_then(|site| windows.get(&site.window))
        .or_else(|| windows.values().next())
        .cloned();
    if opened.is_some() && window.is_none() {
        return Err("Lattice has no window open.".to_string());
    }
    if change.build.is_some() {
        let (shell, _) = view.clone()?;
        if change.build == Some(BuildOp::Start) && !cx.update(|cx| shell.read(cx).can_build(cx)) {
            return Err(
                "This project has no LaTeX document to build: add a .tex file or set the root \
                 document."
                    .to_string(),
            );
        }
    }
    // Validate and make the edits in one step, so nothing changes between.
    let (entry, mut answer) = cx.update(|cx| -> Result<(Option<u64>, Value), String> {
        let mut answer = json!({});
        if cx.try_global::<interface::InterfaceState>().is_none() {
            return Err("This window keeps no interface config.".to_string());
        }
        if let Some(id) = change.undo {
            let known = interface::model(cx)
                .history
                .iter()
                .any(|entry| entry.id == id && !entry.reverted);
            if !known {
                return Err(format!(
                    "Nothing was changed. There is no change {id} to undo."
                ));
            }
        }
        let (edits, mut refused) = interface_edits(&change.set, cx);
        let settings: Vec<(String, Value)> = change
            .set
            .iter()
            .filter(|(id, _)| !in_interface(id))
            .cloned()
            .collect();
        let root = site.as_ref().map(|site| site.root.clone());
        if root.is_none() && settings.iter().any(|(id, _)| id.starts_with("project.")) {
            refused.push("project settings: no project is open".to_string());
        }
        let current = crate::settings::saved(cx);
        let plan = catalog::plan(&current, &settings, &installed(cx));
        let plan = match plan {
            Ok(plan) if refused.is_empty() => plan,
            Ok(_) => return Err(format!("Nothing was changed. {}.", refused.join(". "))),
            Err(error) if refused.is_empty() => return Err(error),
            Err(error) => return Err(format!("{error} {}.", refused.join(". "))),
        };
        if let Some(id) = change.undo {
            let kept = interface::take_back(id, cx)
                .ok_or_else(|| format!("Change {id} could not be taken back."))?;
            answer["undone"] = json!(id);
            if !kept.is_empty() {
                answer["keptAsTheUserSetThem"] = json!(kept);
            }
        }
        let mut entry = None;
        if !change.set.is_empty() {
            // Planned again after an undo, which may have moved the base.
            let plan = match change.undo {
                Some(_) => catalog::plan(&crate::settings::saved(cx), &settings, &installed(cx))?,
                None => plan,
            };
            entry = interface::agent_change(
                AgentChange {
                    by: Actor::Agent(by.clone()),
                    words: change.words.clone(),
                    edits,
                    plan,
                    root,
                },
                cx,
            )?;
            match entry.and_then(|id| {
                interface::model(cx)
                    .history
                    .iter()
                    .find(|entry| entry.id == id)
            }) {
                Some(entry) => {
                    answer["change"] = json!(entry.id);
                    answer["did"] = json!(did(entry));
                }
                None => answer["note"] = json!("Nothing was different, so nothing was changed."),
            }
        }
        Ok((entry, answer))
    })?;
    if let Some((id, (tab, row))) = opened
        && let Some((shell, handle)) = window.clone()
    {
        cx.update(|cx| {
            cx.update_window(handle, |_, window, cx| {
                shell.update(cx, |shell, cx| {
                    shell.show_setting(tab, row, window, cx);
                });
            })
        })
        .map_err(|_| "That window is gone.".to_string())?;
        answer["opened"] = json!(id);
    }
    if let Some(op) = change.build {
        let (shell, handle) = front(site.as_ref(), &windows, cx)?.clone();
        match op {
            BuildOp::Stop => {
                let running = cx
                    .update(|cx| {
                        cx.update_window(handle, |_, window, cx| {
                            shell.update(cx, |shell, cx| shell.stop_agent_build(window, cx))
                        })
                    })
                    .map_err(|_| "That window is gone.".to_string())?;
                answer["build"] = json!(if running {
                    "stopping"
                } else {
                    "no compile was running"
                });
            }
            BuildOp::Start => {
                let settled = cx
                    .update(|cx| {
                        cx.update_window(handle, |_, window, cx| {
                            shell.update(cx, |shell, cx| shell.start_agent_build(window, cx))
                        })
                    })
                    .map_err(|_| "That window is gone.".to_string())?;
                let patience = cx.background_executor().timer(BUILD_PATIENCE);
                answer["build"] = match select(settled, patience).await {
                    Either::Left(_) => cx.update(|cx| build_value(&shell, cx)),
                    Either::Right(_) => {
                        json!({ "state": "running", "note": "Still compiling; app_map shows it." })
                    }
                };
            }
        }
    }
    let picture = match (entry, window) {
        (Some(_), Some((_, handle))) => interface::capture::window_png(handle, cx).await.ok(),
        _ => None,
    };
    Ok(Reply {
        value: answer,
        picture,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// LATT-1344: `app_change {open}` and an item's name both come from the
    /// Settings row the catalog names, so each must be one Settings has.
    #[test]
    fn every_catalog_row_is_a_settings_row() {
        let rows: Vec<&str> = crate::settings::search::entries(true, None)
            .into_iter()
            .filter_map(|entry| entry.id)
            .collect();
        for item in catalog::ITEMS {
            let Some(row) = item.row else {
                continue;
            };
            // Drawn on macOS only.
            if !cfg!(target_os = "macos")
                && matches!(row, "link-destination" | "terminal-option-meta")
            {
                continue;
            }
            assert!(rows.contains(&row), "{}: no row {row}", item.id);
        }
    }

    #[test]
    fn every_place_of_the_interface_map_is_the_interfaces() {
        for anchor in ANCHORS {
            assert!(in_interface(anchor.id), "{}", anchor.id);
            assert!(catalog::item(anchor.id).is_none(), "{}", anchor.id);
        }
    }
}
