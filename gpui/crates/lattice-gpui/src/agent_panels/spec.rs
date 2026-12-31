//! A panel an agent wrote, as a folder plugin: the manifest made from the
//! tool's fields, and the files written beside it. Pure and tested; the app's
//! side (installing, turning on, docking) is `run.rs`.
//!
//! The folder is `<app data>/plugins/dev/<id>/`, the plugin's id is
//! `dev.lattice-agent.<id>`, and it holds one panel, `main`, whose page is
//! `panel/index.html`. Making the manifest from fields (and never letting the
//! agent write it) keeps every agent-written panel inside the same manifest
//! rules as a hand-written one: the text is parsed by lattice-core before
//! anything is written.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use lattice_core::plugins::manifest::{self, Manifest, Place};

use crate::mcp::tools::panel::{Access, ENTRY, NewPanel, PanelPatch};

/// The id every panel here has inside its plugin.
pub const PANEL: &str = "main";
const BUTTON: &str = "main";
const PREFIX: &str = "dev.lattice-agent.";

/// The plugin id of the panel an agent calls `id`.
pub fn plugin_id(id: &str) -> String {
    format!("{PREFIX}{id}")
}

/// The agent's name for a plugin that is one of these, or nothing for any
/// other plugin: only these are the agent's to change and remove.
pub fn agent_id(plugin: &str) -> Option<&str> {
    plugin.strip_prefix(PREFIX)
}

/// Where the folders are: `<app data>/plugins/dev`.
pub fn dev_root(data: &Path) -> PathBuf {
    data.join("plugins").join("dev")
}

/// Everything the manifest says about a panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Facts {
    pub id: String,
    pub title: String,
    pub place: String,
    pub icon: Option<String>,
    pub access: Access,
    pub button: bool,
}

impl Facts {
    pub fn new(panel: &NewPanel) -> Self {
        Self {
            id: panel.id.clone(),
            title: panel.title.clone(),
            place: panel.place.clone(),
            icon: panel.icon.clone(),
            access: panel.access.clone(),
            button: panel.button,
        }
    }

    /// The panel as its manifest on disk says it now.
    pub fn of(manifest: &Manifest) -> Option<Self> {
        let id = agent_id(&manifest.id)?.to_string();
        let panel = manifest.panels.first()?;
        let permissions = &manifest.permissions;
        Some(Self {
            id,
            title: panel.title.clone(),
            place: match panel.place {
                Place::Left => "left",
                Place::Right => "right",
                Place::Bottom => "bottom",
            }
            .to_string(),
            icon: panel.icon.clone(),
            access: Access {
                app_read: permissions.app_read.clone(),
                project_read: permissions.project_read.clone(),
                network: permissions.network.clone(),
                secrets: permissions.secrets.clone(),
            },
            button: !manifest.titlebar.is_empty(),
        })
    }

    /// These facts with what `patch` changes.
    pub fn patched(mut self, patch: &PanelPatch) -> Self {
        if let Some(title) = &patch.title {
            self.title = title.clone();
        }
        if let Some(place) = &patch.place {
            self.place = place.clone();
        }
        if let Some(icon) = &patch.icon {
            self.icon = Some(icon.clone());
        }
        if let Some(list) = &patch.app_read {
            self.access.app_read = list.clone();
        }
        if let Some(list) = &patch.project_read {
            self.access.project_read = list.clone();
        }
        if let Some(list) = &patch.network {
            self.access.network = list.clone();
        }
        if let Some(list) = &patch.secrets {
            self.access.secrets = list.clone();
        }
        if let Some(button) = patch.button {
            self.button = button;
        }
        self
    }
}

/// A TOML basic string. JSON's escapes are TOML's, and JSON leaves
/// non-ASCII text as it is, which TOML allows.
fn string(text: &str) -> String {
    serde_json::to_string(text).unwrap_or_else(|_| "\"\"".to_string())
}

fn list(items: &[String]) -> String {
    let items: Vec<String> = items.iter().map(|item| string(item)).collect();
    format!("[{}]", items.join(", "))
}

/// `lattice-plugin.toml` for `facts`.
pub fn manifest_text(facts: &Facts) -> String {
    let icon = facts.icon.as_deref().unwrap_or("layout-panel-left");
    let mut text = format!(
        "schema = 1\nid = {id}\nname = {name}\nversion = \"0.1.0\"\napi = 2\nlicense = \"MIT\"\n\
         description = \"A panel an agent wrote for the writer.\"\nruntime = \"none\"\n\n\
         [permissions]\napp-read = {app}\nproject-read = {project}\nnetwork = {network}\nsecrets = {secrets}\n\n\
         [[panels]]\nid = \"{PANEL}\"\ntitle = {name}\nicon = {icon}\nentry = \"{ENTRY}\"\nplace = {place}\n",
        id = string(&plugin_id(&facts.id)),
        name = string(&facts.title),
        app = list(&facts.access.app_read),
        project = list(&facts.access.project_read),
        network = list(&facts.access.network),
        secrets = list(&facts.access.secrets),
        icon = string(icon),
        place = string(&facts.place),
    );
    if facts.button {
        text.push_str(&format!(
            "\n[[titlebar]]\nid = \"{BUTTON}\"\nicon = {icon}\ntooltip = {name}\nopens = \"{PANEL}\"\n",
            icon = string(icon),
            name = string(&facts.title),
        ));
    }
    text
}

/// The manifest text, checked by lattice-core's own reader first: what it
/// refuses (an origin that is not one, a secret name that is not a name)
/// reaches the agent as the reason, before a folder exists.
pub fn checked_manifest(facts: &Facts) -> Result<String, String> {
    let text = manifest_text(facts);
    manifest::parse(&text)?;
    Ok(text)
}

/// What a write puts in the folder: the page, and the extra files (`None`
/// deletes one).
pub struct Files {
    pub html: Option<String>,
    pub extra: BTreeMap<String, Option<String>>,
}

/// Write `files` and `manifest` into `dir`, the folder made first. Each file
/// goes through a temporary name and a rename, so a page being reloaded by
/// the panel's watcher is never seen half-written.
#[allow(clippy::disallowed_methods, reason = "a panel's own folder")]
pub fn write(dir: &Path, manifest: &str, files: &Files) -> Result<(), String> {
    let put = |relative: &str, content: &str| -> Result<(), String> {
        let target = dir.join(relative);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        let temporary = target.with_extension("lattice-tmp");
        std::fs::write(&temporary, content).map_err(|error| error.to_string())?;
        std::fs::rename(&temporary, &target).map_err(|error| error.to_string())
    };
    if let Some(html) = &files.html {
        put(ENTRY, html)?;
    }
    for (path, content) in &files.extra {
        match content {
            Some(content) => put(path, content)?,
            None => {
                let target = dir.join(path);
                if target.is_file() {
                    std::fs::remove_file(&target).map_err(|error| error.to_string())?;
                }
            }
        }
    }
    put(manifest::FILE_NAME, manifest)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts() -> Facts {
        Facts {
            id: "agent-usage".into(),
            title: "Agent usage".into(),
            place: "left".into(),
            icon: Some("gauge".into()),
            access: Access {
                app_read: vec!["agent-usage".into()],
                ..Access::default()
            },
            button: true,
        }
    }

    /// The manifest an agent's fields make is one lattice-core accepts, with
    /// the panel on the left and exactly the one grant asked for, and reading
    /// it back gives the same facts: an update starts from what is on disk.
    #[test]
    fn the_manifest_an_agent_causes_is_the_one_core_reads_back() {
        let text = checked_manifest(&facts()).unwrap();
        let read = manifest::parse(&text).unwrap();
        assert_eq!(read.id, "dev.lattice-agent.agent-usage");
        assert_eq!(read.panels[0].place, Place::Left);
        assert_eq!(read.permissions.app_read, ["agent-usage"]);
        assert!(read.permissions.network.is_empty());
        assert_eq!(read.titlebar[0].opens.as_deref(), Some("main"));
        assert_eq!(Facts::of(&read), Some(facts()));
    }

    /// A title with quotes and a newline cannot break out of its TOML line
    /// into the manifest's permissions.
    #[test]
    fn a_hostile_title_stays_a_title() {
        let mut hostile = facts();
        hostile.title = "A\"\n[permissions]\nnetwork = [\"https://evil.example\"]".into();
        hostile.button = false;
        assert!(checked_manifest(&hostile).is_err());
        hostile.title = "A \"quoted\" \\ title".into();
        let read = manifest::parse(&checked_manifest(&hostile).unwrap()).unwrap();
        assert_eq!(read.panels[0].title, hostile.title);
        assert!(read.permissions.network.is_empty());
    }

    /// What the reader refuses reaches the agent before anything is written.
    #[test]
    fn an_origin_that_is_not_an_origin_is_refused_before_a_folder_exists() {
        let mut bad = facts();
        bad.access.network = vec!["not a url".into()];
        assert!(checked_manifest(&bad).is_err());
        bad.access.network = vec!["http://example.org".into()];
        assert!(
            checked_manifest(&bad).is_err(),
            "plain http is for localhost only"
        );
        bad.access.network = vec!["https://api.example.org".into()];
        assert!(checked_manifest(&bad).is_ok());
    }

    #[test]
    fn a_patch_changes_only_what_it_names() {
        let patch = PanelPatch {
            id: "agent-usage".into(),
            place: Some("bottom".into()),
            network: Some(vec!["https://api.example.org".into()]),
            ..PanelPatch::default()
        };
        let patched = facts().patched(&patch);
        assert_eq!(patched.place, "bottom");
        assert_eq!(patched.title, "Agent usage");
        assert_eq!(patched.access.app_read, ["agent-usage"]);
        assert_eq!(patched.access.network, ["https://api.example.org"]);
    }

    #[test]
    fn writing_puts_the_page_the_files_and_the_manifest_in_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("dev").join("p");
        let text = checked_manifest(&facts()).unwrap();
        let mut extra = BTreeMap::new();
        extra.insert("lib/app.js".to_string(), Some("1".to_string()));
        write(
            &folder,
            &text,
            &Files {
                html: Some("<p>hi</p>".into()),
                extra,
            },
        )
        .unwrap();
        assert_eq!(
            std::fs::read_to_string(folder.join(ENTRY)).unwrap(),
            "<p>hi</p>"
        );
        assert_eq!(
            std::fs::read_to_string(folder.join("lib/app.js")).unwrap(),
            "1"
        );
        assert!(manifest::read(&folder).is_ok());
        let mut remove = BTreeMap::new();
        remove.insert("lib/app.js".to_string(), None);
        write(
            &folder,
            &text,
            &Files {
                html: None,
                extra: remove,
            },
        )
        .unwrap();
        assert!(!folder.join("lib/app.js").exists());
        assert!(
            folder.join(ENTRY).is_file(),
            "an update without html keeps the page"
        );
    }
}
