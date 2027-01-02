//! A change in the history with settings in it: an agent's `app_change`,
//! written as one entry, and taking any entry back. The order of the writes
//! and the rules are `lattice_settings::catalog`'s; this hands them the
//! running app.

use std::path::{Path, PathBuf};

use gpui::App;
use lattice_core::project::{self, ManifestSettings};
use lattice_settings::{
    Settings,
    catalog::{self, AgentChange, Host, Kept},
    interface::Interface,
};
use serde_json::Value;

use super::{InterfaceState, changed, now, state, sync_tools};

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

struct Running<'a>(&'a mut App);

impl Host for Running<'_> {
    fn path(&self) -> Option<PathBuf> {
        crate::settings::path(self.0)
    }

    fn settings(&mut self) -> Settings {
        crate::settings::saved(self.0)
    }

    fn replace(&mut self, settings: Settings) {
        crate::settings::replace(self.0, settings);
    }

    fn history(&mut self) -> &mut Interface {
        &mut self.0.global_mut::<InterfaceState>().model
    }

    fn changed(&mut self) {
        changed(self.0);
    }

    fn save_history(&mut self) {
        save_history(self.0);
    }

    fn project_value(&mut self, root: &Path, id: &str) -> Result<Value, String> {
        project_value(root, id)
    }

    fn write_project(&mut self, root: &Path, id: &str, value: &Value) -> Result<(), String> {
        write_project(root, id, value)?;
        // The windows that hold the project show the file as it now is.
        let root = root.to_path_buf();
        self.0
            .defer(move |cx| crate::shell::reload_manifests(&root, cx));
        Ok(())
    }
}

/// Make an agent's change and record it: `None` when nothing differed.
pub fn agent_change(change: AgentChange, cx: &mut App) -> Result<Option<u64>, String> {
    if state(cx).is_none() {
        return Err("This window keeps no interface config.".to_string());
    }
    sync_tools(cx);
    catalog::agent_change(&mut Running(cx), change, now())
}

/// Take back one change. Returns the settings left as they are.
pub fn take_back(id: u64, cx: &mut App) -> Result<Vec<Kept>, String> {
    if state(cx).is_none() {
        return Err("This window keeps no interface config.".to_string());
    }
    sync_tools(cx);
    catalog::take_back(&mut Running(cx), id)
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
