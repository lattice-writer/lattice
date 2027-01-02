//! A change in the history with settings in it: an agent's `app_change`,
//! written as one entry, and taking any entry back. The rules (an exact
//! take-back while nothing else wrote the file, the writer's own later
//! choice kept) are `lattice_settings::catalog`'s; this applies them to the
//! running app.

use std::path::{Path, PathBuf};

use gpui::App;
use lattice_core::project::{self, ManifestSettings};
use lattice_settings::{
    Settings,
    catalog::{self, FileText, Plan, SettingDelta},
    interface::{Actor, Setting},
};
use serde_json::Value;

use super::{InterfaceState, changed, model, now, state, sync_tools};

/// One agent's change, already validated.
pub struct AgentChange {
    pub by: Actor,
    pub words: Option<String>,
    /// Places and colors.
    pub edits: Vec<(String, Setting)>,
    /// Settings, planned on [`crate::settings::saved`].
    pub plan: Plan,
    /// The project the plan's project settings are for.
    pub root: Option<PathBuf>,
}

/// A project's setting as it is, by its catalog id.
pub fn project_value(root: &Path, id: &str) -> Result<Value, String> {
    let manifest = project::read_manifest(root)?;
    match id {
        "project.engine" => Ok(manifest.engine.into()),
        "project.stopOnFirstError" => Ok(manifest.stop_on_first_error.into()),
        "project.shellEscape" => Ok(manifest.trusted.into()),
        _ => Err(format!("{id}: no such project setting")),
    }
}

fn write_project(root: &Path, id: &str, value: &Value) -> Result<(), String> {
    let settings = match id {
        "project.engine" => ManifestSettings {
            engine: value.as_str().map(str::to_string),
            ..ManifestSettings::default()
        },
        "project.stopOnFirstError" => ManifestSettings {
            stop_on_first_error: value.as_bool(),
            ..ManifestSettings::default()
        },
        _ => return Err(format!("{id}: only the user changes it")),
    };
    project::update_manifest_settings(root, settings).map(drop)
}

/// Make the change and record it as one entry: `None` when nothing differed.
/// Nothing stays changed when any part cannot be written.
pub fn agent_change(change: AgentChange, cx: &mut App) -> Result<Option<u64>, String> {
    if state(cx).is_none() {
        return Err("This window keeps no interface config.".to_string());
    }
    sync_tools(cx);
    let path = crate::settings::path(cx);
    let text = |path: &Option<PathBuf>| {
        path.as_deref()
            .and_then(|path| std::fs::read_to_string(path).ok())
    };
    let before = text(&path);
    // The project's file first: it is the one that may be read-only.
    let mut project_deltas = Vec::new();
    if let Some(root) = &change.root {
        for (id, value) in &change.plan.project {
            let was = project_value(root, id)?;
            if was == *value {
                continue;
            }
            if let Err(error) = write_project(root, id, value) {
                restore_project(&project_deltas);
                return Err(format!("Nothing was changed. {id}: {error}"));
            }
            project_deltas.push(SettingDelta {
                id: (*id).to_string(),
                before: was,
                after: value.clone(),
                unit_before: Value::Null,
                was_set: false,
                chosen_since: false,
                unit_chosen: false,
                root: Some(root.display().to_string()),
            });
        }
    }
    let current = crate::settings::saved(cx);
    let mut deltas = match catalog::apply(path.as_deref(), &current, &change.plan) {
        Ok(deltas) => deltas,
        Err(error) => {
            restore_project(&project_deltas);
            return Err(format!("Nothing was changed: {error:#}"));
        }
    };
    if !deltas.is_empty() {
        crate::settings::replace(cx, change.plan.settings.clone());
    }
    deltas.extend(project_deltas);
    let id = cx.global_mut::<InterfaceState>().model.record(
        change.by,
        now(),
        &change.edits,
        change.words,
        deltas,
        None,
    );
    let Some(id) = id else {
        return Ok(None);
    };
    changed(cx);
    // `changed` may write the title bar's tools into the file too, so the
    // text after is read last.
    let after = text(&path);
    if let Some(after) = after
        && before.as_ref() != Some(&after)
    {
        let state = cx.global_mut::<InterfaceState>();
        if let Some(entry) = state.model.history.iter_mut().find(|entry| entry.id == id) {
            entry.file = Some(FileText { before, after });
        }
        save_history(cx);
    }
    Ok(Some(id))
}

/// Put back each project setting the writer has not chosen since; the ids
/// left as they are.
fn restore_project(deltas: &[SettingDelta]) -> Vec<String> {
    let mut kept = Vec::new();
    for delta in deltas {
        let Some(root) = delta.root.as_deref().map(Path::new) else {
            continue;
        };
        let restored = !delta.chosen_since
            && project_value(root, &delta.id).is_ok_and(|value| value == delta.after)
            && write_project(root, &delta.id, &delta.before).is_ok();
        if !restored {
            kept.push(delta.id.clone());
        }
    }
    kept
}

/// Take back one change: its places and colors, and the settings it wrote
/// that the writer has not chosen since. Returns the settings left as they
/// are, or `None` when there is no such change to take back.
pub fn take_back(id: u64, cx: &mut App) -> Option<Vec<String>> {
    state(cx)?;
    sync_tools(cx);
    let entry = model(cx)
        .history
        .iter()
        .find(|entry| entry.id == id && !entry.reverted)?
        .clone();
    let path = crate::settings::path(cx);
    // Decided before anything below writes the file.
    let exact: Option<(PathBuf, FileText)> = path
        .clone()
        .zip(entry.file.clone())
        .filter(|(path, file)| catalog::untouched(path, file, &entry.settings));
    let mut kept = Vec::new();
    if exact.is_none() && entry.settings.iter().any(|delta| delta.root.is_none()) {
        let current = crate::settings::saved(cx);
        match catalog::restore_keys(path.as_deref(), &current, &entry.settings) {
            Ok((settings, left)) => {
                crate::settings::replace(cx, settings);
                kept = left;
            }
            Err(error) => {
                log::warn!("could not take the change back: {error:#}");
                return None;
            }
        }
    }
    kept.extend(restore_project(&entry.settings));
    cx.global_mut::<InterfaceState>().model.revert(id);
    changed(cx);
    if let Some((path, file)) = exact {
        match catalog::restore_text(&path, &file) {
            Ok(settings) => crate::settings::replace(cx, settings),
            Err(error) => log::warn!("could not put the settings file back: {error}"),
        }
    }
    Some(kept)
}

/// The history alone: a writer's choice changes no interface file.
fn save_history(cx: &mut App) {
    let state = cx.global_mut::<InterfaceState>();
    if let Some(dir) = state.dir.clone()
        && let Err(error) = state.model.save_history(&dir)
    {
        log::warn!("could not save the interface history: {error}");
    }
}

/// The writer changed the settings: what an agent set among them is theirs
/// now, and no take-back overrides it.
pub fn writer_chose(before: &Settings, after: &Settings, cx: &mut App) {
    if state(cx).is_some()
        && cx
            .global_mut::<InterfaceState>()
            .model
            .writer_chose(before, after)
    {
        save_history(cx);
    }
}

/// The writer set the setting `id` of the project at `root`.
pub fn writer_chose_project(root: &Path, id: &str, cx: &mut App) {
    if state(cx).is_some()
        && cx
            .global_mut::<InterfaceState>()
            .model
            .writer_chose_project(&root.display().to_string(), id)
    {
        save_history(cx);
    }
}
