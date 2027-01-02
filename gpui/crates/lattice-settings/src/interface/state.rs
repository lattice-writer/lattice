//! The interface as the app holds it: the config, the writer's legacy
//! Title bar tools, and the history of every change with who made it.
//! Everything here is plain data and file text, so the rules that must hold
//! in every case (a change then its undo restores the file byte for byte;
//! a way back is never hidden) are checked without a window.

use std::path::Path;

use serde::{Deserialize, Serialize};

use super::{
    config::{InterfaceConfig, RegionColor, hex, parse_hex},
    registry::{self, ANCHORS},
};
use crate::{
    Choice as _, Settings, TitlebarTool,
    catalog::{self, FileText, SettingDelta},
};

pub const CONFIG_FILE: &str = "interface.json";
pub const HISTORY_FILE: &str = "interface-history.json";
/// The oldest changes fall off past this many.
pub const HISTORY_LIMIT: usize = 200;

/// What one change set: an anchor shown or hidden, or a region's colors.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Setting {
    Hidden(bool),
    Color(RegionColor),
}

/// `hide:<anchor id>` or `color:<region>`.
pub fn hide_target(id: &str) -> String {
    format!("hide:{id}")
}

pub fn color_target(region: &str) -> String {
    format!("color:{region}")
}

/// Who made a change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Actor {
    /// The writer, in Settings.
    Settings,
    /// The writer, from the menu bar or the palette.
    Menu,
    /// An edit made to the config file, by hand or by a program.
    File,
    /// An agent, by name.
    Agent(String),
}

impl Actor {
    pub fn tag(&self) -> String {
        match self {
            Actor::Settings => "settings".into(),
            Actor::Menu => "menu".into(),
            Actor::File => "file".into(),
            Actor::Agent(name) => format!("agent:{name}"),
        }
    }

    pub fn from_tag(tag: &str) -> Self {
        match tag {
            "settings" => Actor::Settings,
            "menu" => Actor::Menu,
            "file" => Actor::File,
            other => Actor::Agent(other.strip_prefix("agent:").unwrap_or(other).to_string()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Delta {
    pub target: String,
    pub before: Setting,
    pub after: Setting,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: u64,
    /// Unix seconds.
    pub at: u64,
    pub by: Actor,
    pub deltas: Vec<Delta>,
    /// The config file's text before and after, `None` for no file, so the
    /// latest change is undone to the same bytes.
    pub before_text: Option<String>,
    pub after_text: String,
    pub reverted: bool,
    /// The writer's words an agent's change answers.
    pub words: Option<String>,
    /// The settings changed with it, and `settings.json` around them.
    pub settings: Vec<SettingDelta>,
    pub file: Option<FileText>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Interface {
    pub config: InterfaceConfig,
    /// The Title bar tools hidden in `settings.json`, which the app keeps
    /// here in step with that file.
    pub tools: Vec<TitlebarTool>,
    /// The config file's text as last read or written; `None` for no file.
    pub raw: Option<String>,
    pub history: Vec<Entry>,
    next_id: u64,
}

impl Interface {
    /// Whether `id` is hidden as the config and the legacy tools say, with
    /// no regard for the map: use [`Interface::hidden`] to draw.
    fn stored_hidden(&self, id: &str) -> bool {
        self.config.hidden.contains(id)
            || (registry::anchor(id).is_some_and(|anchor| anchor.default_hidden)
                && !self.config.shown.contains(id))
            || registry::anchor(id)
                .and_then(|anchor| anchor.legacy)
                .is_some_and(|tool| self.tools.contains(&tool))
    }

    /// Whether the window leaves `id` out. A way back, a region and an id
    /// the map does not know are never hidden, whatever the file says.
    pub fn hidden(&self, id: &str) -> bool {
        registry::may_hide(id) && self.stored_hidden(id)
    }

    pub fn color(&self, region: &str) -> RegionColor {
        self.config.colors.get(region).copied().unwrap_or_default()
    }

    pub fn get(&self, target: &str) -> Setting {
        if let Some(id) = target.strip_prefix("hide:") {
            Setting::Hidden(self.stored_hidden(id))
        } else {
            Setting::Color(self.color(target.strip_prefix("color:").unwrap_or(target)))
        }
    }

    /// Whether `target` is something a change may set.
    pub fn accepts(target: &str, value: &Setting) -> bool {
        match (target.split_once(':'), value) {
            // Only an anchor the map says may be hidden is hidden; showing
            // is always allowed, so a config from a newer version resets.
            (Some(("hide", id)), Setting::Hidden(hidden)) => !*hidden || registry::may_hide(id),
            (Some(("color", region)), Setting::Color(_)) => registry::is_region(region),
            _ => false,
        }
    }

    fn set(&mut self, target: &str, value: &Setting) {
        match (target.split_once(':'), value) {
            (Some(("hide", id)), Setting::Hidden(hidden)) => {
                let legacy = registry::anchor(id).and_then(|anchor| anchor.legacy);
                let default_hidden =
                    registry::anchor(id).is_some_and(|anchor| anchor.default_hidden);
                self.config.hidden.remove(id);
                self.config.shown.remove(id);
                if default_hidden && !*hidden {
                    self.config.shown.insert(id.to_string());
                }
                match legacy {
                    Some(tool) => {
                        self.tools.retain(|item| *item != tool);
                        if *hidden {
                            self.tools.push(tool);
                            // The order the settings file keeps them in.
                            self.tools.sort_by_key(|tool| {
                                TitlebarTool::ALL.iter().position(|item| item == tool)
                            });
                        }
                    }
                    None if *hidden && !default_hidden => {
                        self.config.hidden.insert(id.to_string());
                    }
                    None => {}
                }
            }
            (Some(("color", region)), Setting::Color(color)) => {
                if color.is_empty() {
                    self.config.colors.remove(region);
                } else {
                    self.config.colors.insert(region.to_string(), *color);
                }
            }
            _ => {}
        }
    }

    fn push(&mut self, entry: Entry) -> u64 {
        let id = entry.id;
        self.history.push(entry);
        if self.history.len() > HISTORY_LIMIT {
            self.history.remove(0);
        }
        id
    }

    fn next(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    /// Make these changes as one history entry. Refused targets and values
    /// that are already set change nothing; with nothing left there is no
    /// entry.
    pub fn apply(&mut self, by: Actor, now: u64, edits: &[(String, Setting)]) -> Option<u64> {
        let before_text = self.raw.clone();
        let mut deltas: Vec<Delta> = Vec::new();
        for (target, value) in edits {
            if !Self::accepts(target, value) {
                continue;
            }
            let was = self.get(target);
            if was == *value {
                continue;
            }
            self.set(target, value);
            match deltas.iter_mut().find(|delta| delta.target == *target) {
                Some(delta) => delta.after = value.clone(),
                None => deltas.push(Delta {
                    target: target.clone(),
                    before: was,
                    after: value.clone(),
                }),
            }
        }
        deltas.retain(|delta| delta.before != delta.after);
        if deltas.is_empty() {
            return None;
        }
        let after_text = self.config.to_text();
        self.raw = Some(after_text.clone());
        let id = self.next();
        Some(self.push(Entry {
            id,
            at: now,
            by,
            deltas,
            before_text,
            after_text,
            reverted: false,
            words: None,
            settings: Vec::new(),
            file: None,
        }))
    }

    /// One agent change as one history entry: the interface `edits`, the
    /// `settings` written with them and the settings file around both.
    /// With nothing changed there is no entry.
    pub fn record(
        &mut self,
        by: Actor,
        now: u64,
        edits: &[(String, Setting)],
        words: Option<String>,
        settings: Vec<SettingDelta>,
        file: Option<FileText>,
    ) -> Option<u64> {
        let id = match self.apply(by.clone(), now, edits) {
            Some(id) => id,
            None if settings.is_empty() => return None,
            None => {
                let id = self.next();
                let text = self.raw.clone();
                self.push(Entry {
                    id,
                    at: now,
                    by,
                    deltas: Vec::new(),
                    before_text: text.clone(),
                    after_text: text.unwrap_or_default(),
                    reverted: false,
                    words: None,
                    settings: Vec::new(),
                    file: None,
                })
            }
        };
        let entry = self.history.iter_mut().find(|entry| entry.id == id)?;
        entry.words = words;
        entry.settings = settings;
        entry.file = file;
        Some(id)
    }

    /// The writer changed the settings: what an agent set among them is
    /// theirs now, and no take-back overrides it. Returns whether any was.
    pub fn writer_chose(&mut self, before: &Settings, after: &Settings) -> bool {
        let deltas = self
            .history
            .iter_mut()
            .filter(|entry| !entry.reverted)
            .flat_map(|entry| entry.settings.iter_mut());
        catalog::mark_chosen(deltas, before, after)
    }

    /// The writer set the setting `id` of the project at `root`.
    pub fn writer_chose_project(&mut self, root: &str, id: &str) -> bool {
        let mut any = false;
        for delta in self
            .history
            .iter_mut()
            .filter(|entry| !entry.reverted)
            .flat_map(|entry| entry.settings.iter_mut())
        {
            if delta.id == id && delta.root.as_deref() == Some(root) && !delta.chosen_since {
                delta.chosen_since = true;
                any = true;
            }
        }
        any
    }

    /// Take back the change `id`. The latest change, while the file is as
    /// that change left it, goes back to the file's exact earlier bytes;
    /// any other puts each thing it set back to its earlier value.
    pub fn revert(&mut self, id: u64) -> bool {
        let Some(at) = self.history.iter().position(|entry| entry.id == id) else {
            return false;
        };
        if self.history[at].reverted {
            return false;
        }
        let entry = self.history[at].clone();
        // A change of settings alone leaves the config file as it is; the
        // app takes the settings back.
        if entry.deltas.is_empty() {
            self.history[at].reverted = true;
            return true;
        }
        let exact = self.raw.as_deref() == Some(entry.after_text.as_str());
        for delta in entry.deltas.iter().rev() {
            self.set(&delta.target, &delta.before);
        }
        if exact {
            match &entry.before_text {
                Some(text) => {
                    if let Ok(config) = InterfaceConfig::parse(text) {
                        // The legacy tools were put back above; the file
                        // part is the earlier text as it was.
                        self.config = config;
                        self.raw = Some(text.clone());
                    }
                }
                None => {
                    self.config = InterfaceConfig::default();
                    self.raw = None;
                }
            }
        } else {
            self.raw = Some(self.config.to_text());
        }
        self.history[at].reverted = true;
        true
    }

    /// Take back the latest change not taken back.
    pub fn undo(&mut self) -> Option<u64> {
        let id = self.history.iter().rev().find(|entry| !entry.reverted)?.id;
        self.revert(id).then_some(id)
    }

    /// Every target that is not at its default, and what puts it back.
    pub fn non_default(&self) -> Vec<(String, Setting)> {
        let mut edits: Vec<(String, Setting)> = Vec::new();
        for id in self.config.hidden.iter() {
            let by_default = registry::anchor(id).is_some_and(|anchor| anchor.default_hidden);
            edits.push((hide_target(id), Setting::Hidden(by_default)));
        }
        for id in self.config.shown.iter() {
            edits.push((hide_target(id), Setting::Hidden(true)));
        }
        for tool in &self.tools {
            if let Some(anchor) = registry::anchor_of_tool(*tool) {
                edits.push((hide_target(anchor.id), Setting::Hidden(false)));
            }
        }
        for region in self.config.colors.keys() {
            edits.push((color_target(region), Setting::Color(RegionColor::default())));
        }
        edits
    }

    /// Put the places back as the app starts (two hidden by default) and take
    /// every color off, as one change that can be
    /// taken back.
    pub fn reset_all(&mut self, by: Actor, now: u64) -> Option<u64> {
        let edits = self.non_default();
        self.apply(by, now, &edits)
    }

    /// The config file changed outside the app, to `text` (`None`: it is
    /// gone). A text that does not read leaves the interface as it is.
    /// Returns the entry it recorded, if the file changed anything.
    pub fn adopt_file(&mut self, text: Option<&str>, now: u64) -> Option<u64> {
        if self.raw.as_deref() == text {
            return None;
        }
        let config = match text {
            Some(text) => InterfaceConfig::parse(text).ok()?,
            None => InterfaceConfig::default(),
        };
        let before_text = self.raw.clone();
        let mut deltas = Vec::new();
        let hide_ids: std::collections::BTreeSet<&String> = self
            .config
            .hidden
            .iter()
            .chain(config.hidden.iter())
            .chain(self.config.shown.iter())
            .chain(config.shown.iter())
            .collect();
        let by_default = |id: &str| registry::anchor(id).is_some_and(|a| a.default_hidden);
        for id in hide_ids {
            let was = self.config.hidden.contains(id)
                || (by_default(id) && !self.config.shown.contains(id));
            let now_hidden =
                config.hidden.contains(id) || (by_default(id) && !config.shown.contains(id));
            if was != now_hidden {
                deltas.push(Delta {
                    target: hide_target(id),
                    before: Setting::Hidden(was),
                    after: Setting::Hidden(now_hidden),
                });
            }
        }
        let regions: std::collections::BTreeSet<&String> = self
            .config
            .colors
            .keys()
            .chain(config.colors.keys())
            .collect();
        for region in regions {
            let (was, now_color) = (self.color(region), config.color_of(region));
            if was != now_color {
                deltas.push(Delta {
                    target: color_target(region),
                    before: Setting::Color(was),
                    after: Setting::Color(now_color),
                });
            }
        }
        self.config = config;
        self.raw = text.map(str::to_string);
        if deltas.is_empty() {
            return None;
        }
        let id = self.next();
        Some(self.push(Entry {
            id,
            at: now,
            by: Actor::File,
            deltas,
            before_text,
            after_text: text.unwrap_or_default().to_string(),
            reverted: false,
            words: None,
            settings: Vec::new(),
            file: None,
        }))
    }

    /// `settings.json`'s Title bar tools changed outside this app's own
    /// switches (a hand edit, another copy of the app).
    pub fn adopt_tools(&mut self, tools: &[TitlebarTool], now: u64) -> Option<u64> {
        let mut deltas = Vec::new();
        for anchor in ANCHORS {
            let Some(tool) = anchor.legacy else { continue };
            let (was, is) = (self.tools.contains(&tool), tools.contains(&tool));
            if was != is {
                deltas.push(Delta {
                    target: hide_target(anchor.id),
                    before: Setting::Hidden(was),
                    after: Setting::Hidden(is),
                });
            }
        }
        self.tools = tools.to_vec();
        if deltas.is_empty() {
            return None;
        }
        let id = self.next();
        let text = self.raw.clone();
        Some(self.push(Entry {
            id,
            at: now,
            by: Actor::File,
            deltas,
            before_text: text.clone(),
            after_text: text.unwrap_or_default(),
            reverted: false,
            words: None,
            settings: Vec::new(),
            file: None,
        }))
    }
}

impl InterfaceConfig {
    fn color_of(&self, region: &str) -> RegionColor {
        self.colors.get(region).copied().unwrap_or_default()
    }
}

// The history file, schema 1.

#[derive(Serialize, Deserialize)]
struct StoredHistory {
    schema: u64,
    next_id: u64,
    entries: Vec<StoredEntry>,
}

#[derive(Serialize, Deserialize)]
struct StoredEntry {
    id: u64,
    at: u64,
    by: String,
    #[serde(default)]
    reverted: bool,
    deltas: Vec<StoredDelta>,
    before_text: Option<String>,
    after_text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    words: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    settings: Vec<SettingDelta>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    file: Option<FileText>,
}

#[derive(Serialize, Deserialize)]
struct StoredDelta {
    target: String,
    before: StoredSetting,
    after: StoredSetting,
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum StoredSetting {
    Hidden {
        hidden: bool,
    },
    Color {
        light: Option<String>,
        dark: Option<String>,
    },
}

impl From<&Setting> for StoredSetting {
    fn from(setting: &Setting) -> Self {
        match setting {
            Setting::Hidden(hidden) => StoredSetting::Hidden { hidden: *hidden },
            Setting::Color(color) => StoredSetting::Color {
                light: color.light.map(hex),
                dark: color.dark.map(hex),
            },
        }
    }
}

impl From<StoredSetting> for Setting {
    fn from(stored: StoredSetting) -> Self {
        match stored {
            StoredSetting::Hidden { hidden } => Setting::Hidden(hidden),
            StoredSetting::Color { light, dark } => Setting::Color(RegionColor {
                light: light.as_deref().and_then(parse_hex),
                dark: dark.as_deref().and_then(parse_hex),
            }),
        }
    }
}

impl Interface {
    /// The history file's text.
    pub fn history_text(&self) -> String {
        let stored = StoredHistory {
            schema: 1,
            next_id: self.next_id,
            entries: self
                .history
                .iter()
                .map(|entry| StoredEntry {
                    id: entry.id,
                    at: entry.at,
                    by: entry.by.tag(),
                    reverted: entry.reverted,
                    deltas: entry
                        .deltas
                        .iter()
                        .map(|delta| StoredDelta {
                            target: delta.target.clone(),
                            before: (&delta.before).into(),
                            after: (&delta.after).into(),
                        })
                        .collect(),
                    before_text: entry.before_text.clone(),
                    after_text: entry.after_text.clone(),
                    words: entry.words.clone(),
                    settings: entry.settings.clone(),
                    file: entry.file.clone(),
                })
                .collect(),
        };
        let mut text = serde_json::to_string_pretty(&stored).expect("a history serializes");
        text.push('\n');
        text
    }

    /// Read the history in `text` into this interface; one that does not
    /// read leaves it empty.
    pub fn load_history(&mut self, text: &str) {
        let Ok(stored) = serde_json::from_str::<StoredHistory>(text) else {
            return;
        };
        if stored.schema > 1 {
            return;
        }
        self.next_id = stored.next_id;
        self.history = stored
            .entries
            .into_iter()
            .map(|entry| Entry {
                id: entry.id,
                at: entry.at,
                by: Actor::from_tag(&entry.by),
                deltas: entry
                    .deltas
                    .into_iter()
                    .map(|delta| Delta {
                        target: delta.target,
                        before: delta.before.into(),
                        after: delta.after.into(),
                    })
                    .collect(),
                before_text: entry.before_text,
                after_text: entry.after_text,
                reverted: entry.reverted,
                words: entry.words,
                settings: entry.settings,
                file: entry.file,
            })
            .collect();
        self.next_id = self
            .next_id
            .max(self.history.iter().map(|entry| entry.id).max().unwrap_or(0));
    }

    /// A show of a hidden-by-default place that the history holds but the
    /// config's `shown` list does not (a config written before that list
    /// existed) moves into the list, so the file alone says it from then on.
    /// Returns whether the config changed.
    fn fold_history_shows(&mut self) -> bool {
        let mut shown = std::collections::BTreeSet::new();
        for entry in self.history.iter().filter(|entry| !entry.reverted) {
            for delta in &entry.deltas {
                let Some(id) = delta.target.strip_prefix("hide:") else {
                    continue;
                };
                if !registry::anchor(id).is_some_and(|anchor| anchor.default_hidden) {
                    continue;
                }
                match delta.after {
                    Setting::Hidden(false) => {
                        shown.insert(id.to_string());
                    }
                    Setting::Hidden(true) => {
                        shown.remove(id);
                    }
                    Setting::Color(_) => {}
                }
            }
        }
        let before = self.config.shown.len();
        self.config.shown.extend(
            shown
                .into_iter()
                .filter(|id| !self.config.hidden.contains(id)),
        );
        if self.config.shown.len() == before {
            return false;
        }
        self.raw = Some(self.config.to_text());
        true
    }

    /// The config and history in the state directory `dir`, and why the
    /// config could not be read, if it could not (then it reads as the
    /// defaults, the file left alone for the writer to fix).
    pub fn load(dir: &Path) -> (Self, Option<String>) {
        let mut interface = Interface::default();
        let mut problem = None;
        let path = dir.join(CONFIG_FILE);
        if let Ok(text) = std::fs::read_to_string(&path) {
            match InterfaceConfig::parse(&text) {
                Ok(config) => {
                    interface.config = config;
                    interface.raw = Some(text);
                }
                Err(reason) => problem = Some(format!("{} {reason}", path.display())),
            }
        }
        if let Ok(text) = std::fs::read_to_string(dir.join(HISTORY_FILE)) {
            interface.load_history(&text);
        }
        if problem.is_none()
            && interface.raw.as_deref().is_some_and(lacks_shown_key)
            && interface.fold_history_shows()
            && let Err(error) = interface.save_config(dir)
        {
            log::warn!(
                "could not write {}: {error}",
                dir.join(CONFIG_FILE).display()
            );
        }
        (interface, problem)
    }

    /// Write the config file as `raw` has it: the text, or no file.
    #[allow(clippy::disallowed_methods, reason = "app state, not a project file")]
    pub fn save_config(&self, dir: &Path) -> std::io::Result<()> {
        let path = dir.join(CONFIG_FILE);
        match &self.raw {
            Some(text) => write_whole(&path, text),
            None => match std::fs::remove_file(&path) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
                _ => Ok(()),
            },
        }
    }

    pub fn save_history(&self, dir: &Path) -> std::io::Result<()> {
        write_whole(&dir.join(HISTORY_FILE), &self.history_text())
    }
}

/// Whether a config's text predates the `shown` list: every config this
/// version writes has the key, so a text without it holds no show that
/// the writer has since taken out.
fn lacks_shown_key(text: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(text).is_ok_and(|value| value.get("shown").is_none())
}

/// Beside the target, then moved over it, so a crash leaves the old file.
#[allow(clippy::disallowed_methods, reason = "app state, not a project file")]
fn write_whole(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let partial = path.with_extension("json.partial");
    std::fs::write(&partial, text)?;
    std::fs::rename(&partial, path)
}
