//! `app_map` and `app_change` performed: an agent reads the catalog of
//! settings and the interface map, and changes them, compiles or opens a
//! row of Settings. Everything a call names is checked before anything
//! changes, so one refusal refuses the whole call.

use std::{collections::HashMap, path::Path, time::Duration};

use futures::future::{Either, select};
use gpui::{AnyWindowHandle, App, AppContext as _, AsyncApp, Entity};
use lattice_settings::{
    Settings, SettingsTab,
    catalog::{self, Access, AgentChange, Installed, Item, Kept, in_interface},
    interface::{ANCHORS, Actor, Anchor, Entry, Kind, REGIONS, hex},
};
use serde_json::{Value, json};

use crate::{
    interface::{self, name_of},
    mcp::{
        tools::app::{AppCall, BuildOp, Change},
        world::{BuildState, Site},
    },
    shell::Shell,
};

/// How long `build: start` waits, under the socket's request timeout.
pub(super) const BUILD_PATIENCE: Duration = Duration::from_secs(150);

/// The same for the Agent's panel, whose runtime gives up on a call after 30
/// seconds (`LATTICE_INTERFACE_TOOL_TIMEOUT_MS` in the Synara fork): this
/// leaves time for the picture and the relay.
pub(super) const PANEL_BUILD_PATIENCE: Duration = Duration::from_secs(20);

/// How many of the latest changes the map lists, and of a build's problems.
const RECENT: usize = 8;
const PROBLEMS: usize = 30;

/// Settings whose value says nothing an agent should not read: a short
/// choice, shown though only the writer changes it.
const SHOWN_CHOICES: &[&str] = &[
    "terminal.startIn",
    "overleafSyncMode",
    "overleafRemoteDelete",
    "agentPanelConsent",
    "linkDestination",
];

/// Held in the keychain, which nothing here opens.
const IN_KEYCHAIN: &[&str] = &[
    "modelEndpointKey",
    "overleafAccount",
    "overleafGitToken",
    "literatureKeys",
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

/// Perform a call as the agent `by`, waiting `patience` for a compile.
pub(super) async fn run(
    call: AppCall,
    by: String,
    windows: Windows,
    patience: Duration,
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
        AppCall::Change { change, site } => perform(change, site, by, windows, patience, cx).await,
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
        Value::Null if IN_KEYCHAIN.contains(&id) => "kept in the keychain, not read".to_string(),
        // Per project or beside another file.
        Value::Null => "not in settings.json; `open` shows it".to_string(),
        value @ (Value::Bool(_) | Value::Number(_)) => catalog::written(&value),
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
        Some(root) => interface::project_value(root, id)
            .map_or_else(|error| error, |value| catalog::written(&value)),
        None => "no project open".to_string(),
    };
    let (value, takes, who) = match item.access {
        Access::Agent(accepts) => (
            if item.in_project() {
                project(item.id)
            } else {
                catalog::written(&catalog::value(&settings, item.id))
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
        .chain(entry.settings.iter().map(|delta| {
            format!(
                "{}: {} → {}",
                delta.id,
                catalog::written(&delta.before),
                catalog::written(&delta.after)
            )
        }))
        .collect()
}

/// The compile of the project at `root`, which the window reads only while
/// that project is in front.
fn build_value(shell: &Entity<Shell>, root: &Path, cx: &App) -> Value {
    if shell.read(cx).root(cx).as_deref() != Some(root) {
        return json!({
            "state": "unknown",
            "note": "That project is in a background tab, so its compile cannot be read. Bring it to the front with open_project, or ask the user to switch to its tab.",
        });
    }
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
        if let (Some(shell), Some(site)) = (shell, site) {
            lines.push(format!(
                "Last compile: {}",
                build_value(shell, &site.root, cx)
            ));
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

/// The window showing the site's project in front, which a compile needs.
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
            "That project is in a background tab. Bring it to the front with open_project, or ask the user to switch to its tab."
                .to_string(),
        );
    }
    Ok(view)
}

/// What a take-back left as it is, in the ids an agent uses.
fn report_kept(answer: &mut Value, kept: &[Kept]) {
    let writers: Vec<&str> = kept
        .iter()
        .filter(|kept| kept.later.is_none())
        .map(|kept| kept.id.as_str())
        .collect();
    if !writers.is_empty() {
        answer["keptAsTheUserSetThem"] = json!(writers);
    }
    let later: Vec<Value> = kept
        .iter()
        .filter_map(|kept| Some(json!({ "id": kept.id, "heldByChange": kept.later? })))
        .collect();
    if !later.is_empty() {
        answer["heldByLaterChanges"] = json!(later);
    }
}

async fn perform(
    change: Change,
    site: Option<Site>,
    by: String,
    windows: Windows,
    patience: Duration,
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
        let root = site.as_ref().map(|site| site.root.clone());
        let (edits, plan) = catalog::request(
            &change.set,
            interface::model(cx),
            &crate::settings::saved(cx),
            &installed(cx),
            root.is_some(),
        )?;
        if let Some(id) = change.undo {
            let kept = interface::take_back(id, cx)?;
            answer["undone"] = json!(id);
            report_kept(&mut answer, &kept);
        }
        let mut entry = None;
        if !change.set.is_empty() {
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
        let shown = cx
            .update(|cx| {
                cx.update_window(handle, |_, window, cx| {
                    shell.update(cx, |shell, cx| shell.show_setting(tab, row, window, cx))
                })
            })
            .map_err(|_| "That window is gone.".to_string())?;
        if shown {
            answer["opened"] = json!(id);
        } else {
            answer["notOpened"] = json!(
                "Settings could not show it now: a window is still writing to its project, or \
                 the row needs an open project."
            );
        }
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
                let patience = cx.background_executor().timer(patience);
                answer["build"] = match select(settled, patience).await {
                    Either::Left(_) => {
                        let root = site.as_ref().map(|site| site.root.clone());
                        cx.update(|cx| build_value(&shell, &root.unwrap_or_default(), cx))
                    }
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
}
