//! An agent's call and its take-back, over whatever holds the settings and
//! the history: the app, or a test's stand-in. The order of the writes is
//! here so the rules are checked on the order the app runs.

use std::path::{Path, PathBuf};

use serde_json::Value;

use super::{
    DEFAULT, FileText, Installed, Plan, SettingDelta, apply, plan, restore_keys, restore_text,
    same, unit, untouched,
};
use crate::{
    Settings,
    interface::{
        ANCHORS, Actor, Interface, REGIONS, RegionColor, Setting, color_target, hide_target,
        may_hide, parse_hex, plugin_button_of,
    },
};

/// What a change is written into.
pub trait Host {
    /// `settings.json`; none for a run that keeps nothing.
    fn path(&self) -> Option<PathBuf>;
    /// The settings as the file keeps them.
    fn settings(&mut self) -> Settings;
    /// Use settings already written to the file.
    fn replace(&mut self, settings: Settings);
    fn history(&mut self) -> &mut Interface;
    /// The interface changed: save it, carry the title bar's tools into the
    /// settings and redraw.
    fn changed(&mut self);
    fn save_history(&mut self);
    fn project_value(&mut self, root: &Path, id: &str) -> Result<Value, String>;
    fn write_project(&mut self, root: &Path, id: &str, value: &Value) -> Result<(), String>;
}

/// Whether `id` is the interface map's, not the settings catalog's.
pub fn in_interface(id: &str) -> bool {
    id == "interface"
        || id.starts_with("region.")
        || plugin_button_of(id).is_some()
        || ANCHORS.iter().any(|anchor| anchor.id == id)
}

/// The places and colors `set` asks for, and why any of them is refused.
fn interface_edits(
    set: &[(String, Value)],
    interface: &Interface,
) -> (Vec<(String, Setting)>, Vec<String>) {
    let mut edits: Vec<(String, Setting)> = Vec::new();
    let mut colors: Vec<(&str, RegionColor)> = Vec::new();
    let mut refused = Vec::new();
    // Everything back first, so a place or color set beside it wins.
    for (_, value) in set.iter().filter(|(id, _)| id == "interface") {
        if value.as_str() == Some(DEFAULT) {
            edits.extend(interface.non_default());
        } else {
            refused.push("interface: takes \"default\"".to_string());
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
            let color = match (text, text.and_then(parse_hex)) {
                (Some(DEFAULT), _) => None,
                (_, Some(rgb)) => Some(rgb),
                _ => {
                    refused.push(format!("{id}: takes #rrggbb or \"default\""));
                    continue;
                }
            };
            let index = match colors.iter().position(|(known, _)| *known == region) {
                Some(index) => index,
                None => {
                    colors.push((region, interface.color(region)));
                    colors.len() - 1
                }
            };
            match appearance {
                "light" => colors[index].1.light = color,
                _ => colors[index].1.dark = color,
            }
            continue;
        }
        let by_default = ANCHORS
            .iter()
            .any(|anchor| anchor.id == id && anchor.default_hidden);
        let hidden = match text {
            Some("hidden") => true,
            Some("shown") => false,
            Some(DEFAULT) => by_default,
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

/// Everything `set` asks for, checked together: one refusal refuses it all.
pub fn request(
    set: &[(String, Value)],
    interface: &Interface,
    current: &Settings,
    installed: &Installed,
    has_project: bool,
) -> Result<(Vec<(String, Setting)>, Plan), String> {
    let (edits, mut refused) = interface_edits(set, interface);
    let settings: Vec<(String, Value)> = set
        .iter()
        .filter(|(id, _)| !in_interface(id))
        .cloned()
        .collect();
    if !has_project && settings.iter().any(|(id, _)| id.starts_with("project.")) {
        refused.push("project settings: no project is open".to_string());
    }
    match plan(current, &settings, installed) {
        Ok(plan) if refused.is_empty() => Ok((edits, plan)),
        Ok(_) => Err(format!("Nothing was changed. {}.", refused.join(". "))),
        Err(error) if refused.is_empty() => Err(error),
        Err(error) => Err(format!("{error} {}.", refused.join(". "))),
    }
}

/// One agent's change, already checked by [`request`].
pub struct AgentChange {
    pub by: Actor,
    pub words: Option<String>,
    /// Places and colors.
    pub edits: Vec<(String, Setting)>,
    /// Settings, planned on [`Host::settings`].
    pub plan: Plan,
    /// The project the plan's project settings are for.
    pub root: Option<PathBuf>,
}

/// Put project settings back to what they were before this same call.
fn undo_project(host: &mut impl Host, written: &[SettingDelta]) {
    for delta in written {
        if let Some(root) = &delta.root
            && let Err(error) = host.write_project(Path::new(root), &delta.id, &delta.before)
        {
            log::warn!("could not put {} back: {error}", delta.id);
        }
    }
}

/// Make the change and record it as one entry: `None` when nothing differed.
/// Nothing stays changed when any part cannot be written.
pub fn agent_change(
    host: &mut impl Host,
    change: AgentChange,
    now: u64,
) -> Result<Option<u64>, String> {
    let path = host.path();
    let text = |path: &Option<PathBuf>| {
        path.as_deref()
            .and_then(|path| std::fs::read_to_string(path).ok())
    };
    let before = text(&path);
    // The project's file first: it is the one that may be read-only.
    let mut written = Vec::new();
    if let Some(root) = &change.root {
        for (id, value) in &change.plan.project {
            let result = host.project_value(root, id).and_then(|was| {
                if was != *value {
                    host.write_project(root, id, value)?;
                    written.push(SettingDelta {
                        id: (*id).to_owned(),
                        before: was,
                        after: value.clone(),
                        unit_before: Value::Null,
                        was_set: false,
                        chosen_since: false,
                        unit_chosen: false,
                        root: Some(root.display().to_string()),
                    });
                }
                Ok(())
            });
            if let Err(error) = result {
                undo_project(host, &written);
                return Err(format!("Nothing was changed. {id}: {error}"));
            }
        }
    }
    let current = host.settings();
    // The earlier text can go back whole only if it says what was in use:
    // not a file that does not read, or one deleted under the settings.
    let faithful = path.as_deref().is_some_and(|path| match &before {
        Some(text) => crate::parse_text(path, text).as_ref() == Ok(&current),
        None => current == Settings::default(),
    });
    let mut deltas = match apply(path.as_deref(), &current, &change.plan) {
        Ok(deltas) => deltas,
        Err(error) => {
            undo_project(host, &written);
            return Err(format!("Nothing was changed: {error:#}"));
        }
    };
    if !deltas.is_empty() {
        host.replace(change.plan.settings.clone());
    }
    deltas.extend(written);
    let Some(id) = host
        .history()
        .record(change.by, now, &change.edits, change.words, deltas, None)
    else {
        return Ok(None);
    };
    host.changed();
    // `changed` may write the title bar's tools into the file too, so the
    // text after is read last.
    if let Some(after) = text(&path)
        && faithful
        && before.as_ref() != Some(&after)
    {
        if let Some(entry) = host.history().history.iter_mut().find(|e| e.id == id) {
            entry.file = Some(FileText { before, after });
        }
        host.save_history();
    }
    Ok(Some(id))
}

/// A setting a take-back left as it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Kept {
    pub id: String,
    /// The later change that built on it and now holds its earlier value;
    /// none when the writer set it since.
    pub later: Option<u64>,
}

/// The first later change not taken back that built directly on what
/// `delta` set.
fn built_on(interface: &Interface, change: u64, delta: &SettingDelta) -> Option<u64> {
    if delta.chosen_since {
        return None;
    }
    interface
        .history
        .iter()
        .filter(|entry| entry.id > change && !entry.reverted)
        .find(|entry| {
            entry.settings.iter().any(|later| {
                later.id == delta.id
                    && later.root == delta.root
                    && same(&later.before, &delta.after)
            })
        })
        .map(|entry| entry.id)
}

/// Whether a change made after `change` and not taken back shares the
/// `userSet` mark of `delta`, even one whose values net to what `delta` found.
fn marked_later(interface: &Interface, change: u64, delta: &SettingDelta) -> bool {
    interface
        .history
        .iter()
        .filter(|entry| entry.id > change && !entry.reverted)
        .flat_map(|entry| &entry.settings)
        .any(|later| later.root.is_none() && unit(&later.id) == unit(&delta.id))
}

/// Give the later changes what `gone`, now taken back, had replaced, so
/// taking them back returns to before both. Only up to the next change of
/// the same setting: those after it start from what that one set. The mark
/// passes to the next change of its unit alone: that one holds it for the rest.
fn hand_over(interface: &mut Interface, change: u64, gone: &SettingDelta) {
    let mut passed = false;
    let mut mark_passed = false;
    for entry in interface
        .history
        .iter_mut()
        .filter(|entry| entry.id > change && !entry.reverted)
    {
        let mut moved = false;
        let mut reached = false;
        for later in entry.settings.iter_mut() {
            if later.root != gone.root || unit(&later.id) != unit(&gone.id) {
                continue;
            }
            // The mark the gone change made is not the writer's.
            if !mark_passed && !gone.was_set && !gone.unit_chosen {
                later.was_set = false;
            }
            reached |= later.id == gone.id;
            moved = true;
            if passed {
                continue;
            }
            if gone.root.is_none() {
                match gone.id.split_once('.') {
                    Some((name, key)) if name == unit(&gone.id) => {
                        later.unit_before[key] = gone.before.clone();
                    }
                    _ => later.unit_before = gone.before.clone(),
                }
            }
            if later.id == gone.id && same(&later.before, &gone.after) {
                later.before = gone.before.clone();
            }
        }
        passed |= reached;
        mark_passed |= moved;
        // Its earlier text holds what is being taken back.
        if moved {
            entry.file = None;
        }
    }
}

/// Take back one change: its places and colors, and the settings it wrote
/// that neither the writer nor a later change has set since. The history
/// marks it only once the files are back.
pub fn take_back(host: &mut impl Host, id: u64) -> Result<Vec<Kept>, String> {
    let entry = host
        .history()
        .history
        .iter()
        .find(|entry| entry.id == id && !entry.reverted)
        .cloned()
        .ok_or_else(|| format!("There is no change {id} to undo."))?;
    let mut kept = Vec::new();
    let mut own = Vec::new();
    // Whether a later change still needs a mark this one made.
    let mut held = false;
    for delta in &entry.settings {
        match built_on(host.history(), id, delta) {
            Some(later) => kept.push(Kept {
                id: delta.id.clone(),
                later: Some(later),
            }),
            None => {
                let mut delta = delta.clone();
                if delta.root.is_none()
                    && !delta.was_set
                    && marked_later(host.history(), id, &delta)
                {
                    delta.was_set = true;
                    held = true;
                }
                own.push(delta);
            }
        }
    }
    let writers = |id: &str| Kept {
        id: id.to_owned(),
        later: None,
    };
    // The project's file first: it is the one that may be read-only.
    let mut restored: Vec<SettingDelta> = Vec::new();
    let mut failed = None;
    for delta in own.iter().filter(|delta| delta.root.is_some()) {
        let Some(root) = delta.root.as_deref().map(Path::new) else {
            continue;
        };
        if delta.chosen_since
            || !host
                .project_value(root, &delta.id)
                .is_ok_and(|value| value == delta.after)
        {
            kept.push(writers(&delta.id));
        } else if let Err(error) = host.write_project(root, &delta.id, &delta.before) {
            failed = Some(error);
            break;
        } else {
            restored.push(delta.clone());
        }
    }
    let path = host.path();
    // Decided before anything below writes the file.
    let exact: Option<(PathBuf, FileText)> = path
        .clone()
        .zip(entry.file.clone())
        // Its earlier bytes lack a mark that is held.
        .filter(|(path, file)| {
            !held && own.len() == entry.settings.len() && untouched(path, file, &own)
        });
    if failed.is_none() {
        match &exact {
            Some((path, file)) => match restore_text(path, file) {
                Ok(settings) => host.replace(settings),
                Err(error) => failed = Some(error.to_string()),
            },
            None if own.iter().any(|delta| delta.root.is_none()) => {
                let current = host.settings();
                match restore_keys(path.as_deref(), &current, &own) {
                    Ok((settings, left)) => {
                        host.replace(settings);
                        kept.extend(left.iter().map(|id| writers(id)));
                    }
                    Err(error) => failed = Some(format!("{error:#}")),
                }
            }
            None => {}
        }
    }
    if let Some(error) = failed {
        for delta in &mut restored {
            std::mem::swap(&mut delta.before, &mut delta.after);
        }
        undo_project(host, &restored);
        return Err(format!("Change {id} could not be taken back: {error}"));
    }
    for delta in &entry.settings {
        let chosen = kept.iter().any(|k| k.id == delta.id && k.later.is_none());
        if !chosen {
            hand_over(host.history(), id, delta);
        }
    }
    host.history().revert(id);
    host.changed();
    // `changed` wrote the tools only if they differ; the exact bytes win.
    if let Some((path, file)) = &exact
        && let Ok(settings) = restore_text(path, file)
    {
        host.replace(settings);
    }
    host.save_history();
    Ok(kept)
}
