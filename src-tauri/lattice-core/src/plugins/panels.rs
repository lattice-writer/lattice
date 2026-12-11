//! Panels and title bar buttons (plugin API level 2): which of them the
//! window may show, what a panel's page may ask the app for, and the
//! sandbox its page is served in.
//!
//! A panel is a page of the plugin's own folder shown in a webview island.
//! It has no process and no file access of its own: the shell serves that
//! one folder, on an origin of its own, under the policy [`policy`] builds,
//! and the page reaches Lattice only through [`PluginHost::panel_read`], the
//! broker below. Its one rule: a request succeeds exactly when the plugin's
//! manifest declares that data **and** the writer granted it ([`allowed`]).
//! A request that fails says which of the two was missing, so a page can tell
//! the writer what to enable.
//!
//! Nothing here reads a project folder: the panels are the installed
//! plugins', which only the writer installs and enables.

use super::{
    broker::Broker,
    manifest::{PanelSpec, Place, TitlebarButton},
    protocol::{AppRead, Permissions, ProjectRead},
    PluginHost, ProjectInput,
};
use serde::Serialize;
use serde_json::{json, Value};
use std::path::PathBuf;

/// What a panel's page may ask for, by the name it asks with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Topic {
    /// The project's name, main document, active file, bibliography paths,
    /// selection and cursor (`project-read = ["context"]`).
    Context,
    /// Parsed `.bib` entries (`project-read = ["bibliography"]`).
    Bibliography,
    /// App data (`app-read = [...]`).
    App(AppRead),
}

impl Topic {
    pub const ALL: [Topic; 4] = [
        Topic::Context,
        Topic::Bibliography,
        Topic::App(AppRead::BuildStatus),
        Topic::App(AppRead::AgentUsage),
    ];

    /// The name a page asks with.
    pub fn name(self) -> &'static str {
        match self {
            Self::Context => "project.context",
            Self::Bibliography => "project.bibliography",
            Self::App(AppRead::BuildStatus) => "app.build-status",
            Self::App(AppRead::AgentUsage) => "app.agent-usage",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|topic| topic.name() == name)
    }

    /// The permission line a denial names, as the manifest writes it.
    fn permission(self) -> String {
        match self {
            Self::Context => "project-read: context".into(),
            Self::Bibliography => "project-read: bibliography".into(),
            Self::App(read) => format!("app-read: {}", read.name()),
        }
    }
}

impl Permissions {
    /// Whether these permissions hold the one `topic` needs.
    fn holds(&self, topic: Topic) -> bool {
        match topic {
            Topic::Context => self.reads(ProjectRead::Context),
            Topic::Bibliography => self.reads(ProjectRead::Bibliography),
            Topic::App(read) => self.app_read.contains(&read),
        }
    }
}

/// Why a panel's request was refused.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "code", rename_all = "camelCase")]
pub enum PanelError {
    /// The plugin is not installed, or is off, blocked or waiting for the
    /// writer to review new permissions.
    Unavailable,
    /// No such data.
    UnknownTopic,
    /// The manifest does not declare it.
    NotDeclared { permission: String },
    /// The manifest declares it and the writer has not granted it.
    NotGranted { permission: String },
    /// The data could not be read now.
    Failed { message: String },
}

impl std::fmt::Display for PanelError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unavailable => f.write_str("This plugin is not available."),
            Self::UnknownTopic => f.write_str("There is no such data."),
            Self::NotDeclared { permission } => {
                write!(f, "This plugin's manifest does not declare {permission}.")
            }
            Self::NotGranted { permission } => {
                write!(f, "This plugin was not granted {permission}.")
            }
            Self::Failed { message } => f.write_str(message),
        }
    }
}

/// The rule: `topic` is allowed exactly when `declared` (what the manifest
/// asks for) holds it and `granted` (what the writer approved) holds it.
pub fn allowed(
    declared: &Permissions, granted: &Permissions, topic: Topic,
) -> Result<(), PanelError> {
    let permission = topic.permission();
    if !declared.holds(topic) {
        return Err(PanelError::NotDeclared { permission });
    }
    if !granted.holds(topic) {
        return Err(PanelError::NotGranted { permission });
    }
    Ok(())
}

/// What the shell can tell a panel about itself: the app's own state, which
/// the host does not hold.
pub trait PanelData {
    /// The project open now, as a command would see it.
    fn project(&self) -> Option<ProjectInput>;
    /// The app data `read` names.
    fn app(&self, read: AppRead) -> Value;
}

/// One panel the window may show now.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PanelEntry {
    pub plugin_id: String,
    pub plugin_name: String,
    pub id: String,
    pub title: String,
    pub icon: Option<String>,
    pub place: Place,
    /// The plugin's folder, which is all the page is served from.
    pub dir: PathBuf,
    /// The page, relative to `dir`.
    pub entry: String,
    /// The origins the page may fetch from: the `network` origins the
    /// manifest declares and the writer granted.
    pub network: Vec<String>,
    /// Whether the folder is the writer's own (a folder install), whose edits
    /// reload the panel.
    pub folder: bool,
}

/// One title bar button the window may draw now.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ButtonEntry {
    pub plugin_id: String,
    pub plugin_name: String,
    pub button: TitlebarButton,
}

/// The sandbox a panel's page is served under: nothing loads or connects
/// except the plugin's own folder, `data:` images and fonts, and the
/// `network` origins the writer granted. Scripts and styles may be inline
/// (a one-file panel is the common case); the folder is the plugin's own, and
/// what the page may do is bounded by this list, not by its code.
pub fn policy(origin: &str, network: &[String]) -> String {
    let remote = network.join(" ");
    let connect = if remote.is_empty() { String::new() } else { format!(" {remote}") };
    [
        "default-src 'none'".to_string(),
        format!("script-src {origin} 'unsafe-inline'"),
        format!("style-src {origin} 'unsafe-inline'"),
        format!("img-src {origin} data: blob:{connect}"),
        format!("font-src {origin} data:"),
        format!("media-src {origin} data: blob:"),
        format!("connect-src {origin}{connect}"),
        "frame-src 'none'".to_string(),
        "object-src 'none'".to_string(),
        "form-action 'none'".to_string(),
        "base-uri 'none'".to_string(),
    ]
    .join("; ")
}

impl PluginHost {
    /// The panels of enabled plugins whose grant still covers what they ask
    /// for. Empty where plugins cannot run.
    pub fn panels(&self) -> Vec<PanelEntry> {
        self.running().flat_map(|record| entries(&record)).collect()
    }

    /// The title bar buttons of those plugins; a button whose panel or
    /// command is gone is not listed (the manifest check refuses it, but a
    /// stored manifest is read as it was).
    pub fn titlebar_buttons(&self) -> Vec<ButtonEntry> {
        self.running()
            .flat_map(|record| {
                let (id, name) = (record.id.clone(), record.manifest.name.clone());
                let manifest = record.manifest;
                manifest
                    .titlebar
                    .iter()
                    .filter(|b| match (&b.opens, &b.command) {
                        (Some(panel), None) => manifest.panel(panel).is_some(),
                        (None, Some(command)) => manifest.command(command).is_some(),
                        _ => false,
                    })
                    .map(|button| ButtonEntry {
                        plugin_id: id.clone(),
                        plugin_name: name.clone(),
                        button: button.clone(),
                    })
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    /// The enabled plugin records the window may draw from.
    fn running(&self) -> impl Iterator<Item = super::Record> + '_ {
        let records = if super::AVAILABLE { self.store().records().unwrap_or_default() } else { vec![] };
        records.into_iter().filter(|r| {
            r.enabled
                && r.granted.as_ref().is_some_and(|g| r.manifest.permissions().within(g))
                && self.turned_off(r).is_none()
        })
    }

    /// Answer a panel's request for `topic`, if the plugin declares it and
    /// the writer granted it. Reads the store each time, so a plugin turned
    /// off, or asking for more than was granted, is refused at once.
    pub fn panel_read(
        &self, plugin_id: &str, topic: &str, data: &dyn PanelData,
    ) -> Result<Value, PanelError> {
        let topic = Topic::parse(topic).ok_or(PanelError::UnknownTopic)?;
        let record = self
            .running()
            .find(|r| r.id == plugin_id)
            .ok_or(PanelError::Unavailable)?;
        let granted = record.granted.clone().unwrap_or_default();
        allowed(&record.manifest.permissions(), &granted, topic)?;
        match topic {
            Topic::App(read) => Ok(data.app(read)),
            Topic::Context => {
                let project = data.project();
                let context = super::context(project.as_ref(), &granted);
                serde_json::to_value(context)
                    .map_err(|e| PanelError::Failed { message: e.to_string() })
            }
            Topic::Bibliography => {
                let project = data.project().ok_or_else(|| PanelError::Failed {
                    message: "No project is open.".into(),
                })?;
                let broker = Broker {
                    plugin_id: &record.id,
                    granted: &granted,
                    project_root: Some(project.root.as_path()),
                    secrets: self.secrets.as_ref(),
                };
                broker
                    .handle("bibliography/entries", json!({}))
                    .map_err(|e| PanelError::Failed { message: e.message })
            }
        }
    }
}

fn entries(record: &super::Record) -> Vec<PanelEntry> {
    let granted = record.granted.clone().unwrap_or_default();
    // Declared and granted, as every panel request is.
    let network: Vec<String> = record
        .manifest
        .permissions()
        .network
        .into_iter()
        .filter(|origin| granted.network.contains(origin))
        .collect();
    record
        .manifest
        .panels
        .iter()
        .map(|panel: &PanelSpec| PanelEntry {
            plugin_id: record.id.clone(),
            plugin_name: record.manifest.name.clone(),
            id: panel.id.clone(),
            title: panel.title.clone(),
            icon: panel.icon.clone(),
            place: panel.place,
            dir: record.dir.clone(),
            entry: panel.entry.clone(),
            network: network.clone(),
            folder: matches!(record.source, super::Source::Folder { .. }),
        })
        .collect()
}

#[cfg(test)]
mod tests;
