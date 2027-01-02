//! Making a planned change in `settings.json` and taking it back. Taking it
//! back while nothing else wrote the file puts back its exact earlier bytes;
//! otherwise each setting goes back only if the writer has not chosen it
//! since, with its `userSet` mark.

use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{Plan, at, put, same};
use crate::{Settings, USER_SET_KEY, write_with};

/// One setting an agent changed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettingDelta {
    pub id: String,
    pub before: Value,
    pub after: Value,
    /// The whole `userSet` unit before the change (`terminal` is one unit),
    /// and whether it was marked the writer's then.
    #[serde(default)]
    pub unit_before: Value,
    #[serde(default)]
    pub was_set: bool,
    /// The writer set it since, so taking the change back leaves it.
    #[serde(default)]
    pub chosen_since: bool,
    /// The writer set something of its unit since, so the unit stays theirs.
    #[serde(default)]
    pub unit_chosen: bool,
    /// The project folder, for a project's setting.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root: Option<String>,
}

/// `settings.json` around a change; `before` is `None` for no file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileText {
    pub before: Option<String>,
    pub after: String,
}

pub(super) fn unit(id: &str) -> &str {
    match id.split_once('.') {
        Some(("terminal", _)) => "terminal",
        _ => id,
    }
}

fn marked(text: Option<&str>, unit: &str) -> bool {
    text.and_then(|text| serde_json::from_str::<Value>(text).ok())
        .and_then(|file| file.get(USER_SET_KEY)?.as_array().cloned())
        .is_some_and(|set| set.iter().any(|key| key.as_str() == Some(unit)))
}

fn set_marks(file: &mut Value, add: &[String], remove: &[String]) {
    let mut set: std::collections::BTreeSet<String> = file
        .get(USER_SET_KEY)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|key| key.as_str().map(str::to_owned))
        .collect();
    set.extend(add.iter().cloned());
    set.retain(|key| !remove.contains(key));
    let Some(object) = file.as_object_mut() else {
        return;
    };
    if set.is_empty() {
        object.remove(USER_SET_KEY);
    } else {
        object.insert(USER_SET_KEY.into(), set.into_iter().collect());
    }
}

/// Write the plan's settings to `path` (none for a run that keeps nothing),
/// as the writer's own choices, which no later default overrides. Returns
/// what changed, for the history.
pub fn apply(
    path: Option<&Path>,
    current: &Settings,
    plan: &Plan,
) -> anyhow::Result<Vec<SettingDelta>> {
    let (before, after) = (current.to_value(), plan.settings.to_value());
    let text = path.and_then(|path| std::fs::read_to_string(path).ok());
    let deltas: Vec<SettingDelta> = plan
        .changed
        .iter()
        .map(|id| SettingDelta {
            id: (*id).to_owned(),
            before: at(&before, id),
            after: at(&after, id),
            unit_before: at(&before, unit(id)),
            was_set: marked(text.as_deref(), unit(id)),
            chosen_since: false,
            unit_chosen: false,
            root: None,
        })
        .collect();
    if let Some(path) = path
        && !deltas.is_empty()
    {
        let units: Vec<String> = deltas
            .iter()
            .map(|delta| unit(&delta.id).to_owned())
            .collect();
        write_with(path, &plan.settings, |file| set_marks(file, &units, &[]))?;
    }
    Ok(deltas)
}

/// Whether the file is still as the change left it and the writer has chosen
/// none of it since, so its earlier bytes can go back whole.
pub fn untouched(path: &Path, file: &FileText, deltas: &[SettingDelta]) -> bool {
    deltas.iter().all(|delta| !delta.unit_chosen)
        && std::fs::read_to_string(path).is_ok_and(|text| text == file.after)
}

/// Put the file back as it was before the change, and read it.
#[allow(clippy::disallowed_methods, reason = "app state, not a project file")]
pub fn restore_text(path: &Path, file: &FileText) -> std::io::Result<Settings> {
    match &file.before {
        Some(text) => {
            let partial = path.with_extension("json.partial");
            std::fs::write(&partial, text)?;
            std::fs::rename(&partial, path)?;
            Ok(serde_json::from_str::<Value>(text)
                .map(|value| Settings::from_value(&value))
                .unwrap_or_default())
        }
        None => {
            std::fs::remove_file(path)?;
            Ok(Settings::default())
        }
    }
}

/// Put each setting of `deltas` back where the writer has not chosen it
/// since, and write the result. Returns the settings and the ids kept.
pub fn restore_keys(
    path: Option<&Path>,
    current: &Settings,
    deltas: &[SettingDelta],
) -> anyhow::Result<(Settings, Vec<String>)> {
    let mut file = current.to_value();
    let mut kept = Vec::new();
    let mut restored = Vec::new();
    for delta in deltas.iter().filter(|delta| delta.root.is_none()) {
        if !delta.chosen_since && same(&at(&file, &delta.id), &delta.after) {
            put(&mut file, &delta.id, delta.before.clone());
            restored.push(delta);
        } else {
            kept.push(delta.id.clone());
        }
    }
    let settings = Settings::from_value(&file);
    if let Some(path) = path
        && !restored.is_empty()
    {
        let now = settings.to_value();
        let unmark: Vec<String> = restored
            .iter()
            .filter(|delta| {
                !delta.was_set
                    && !delta.unit_chosen
                    && same(&at(&now, unit(&delta.id)), &delta.unit_before)
            })
            .map(|delta| unit(&delta.id).to_owned())
            .collect();
        write_with(path, &settings, |file| set_marks(file, &[], &unmark))?;
    }
    Ok((settings, kept))
}

/// The writer changed the settings from `before` to `after`: what an agent
/// set among them is theirs now. Returns whether any delta was marked.
pub fn mark_chosen<'a>(
    deltas: impl Iterator<Item = &'a mut SettingDelta>,
    before: &Settings,
    after: &Settings,
) -> bool {
    let (before, after) = (before.to_value(), after.to_value());
    let mut any = false;
    for delta in deltas.filter(|delta| delta.root.is_none()) {
        if !delta.unit_chosen && at(&before, unit(&delta.id)) != at(&after, unit(&delta.id)) {
            delta.unit_chosen = true;
            any = true;
        }
        if !delta.chosen_since && at(&before, &delta.id) != at(&after, &delta.id) {
            delta.chosen_since = true;
            any = true;
        }
    }
    any
}
