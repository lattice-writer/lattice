//! `lattice-plugin.toml`: who a plugin is, how it runs, what it may touch
//! and which commands it adds.
//!
//! Three version axes stay apart: `schema` (this file's format), `api`
//! (the lowest host API level the plugin needs) and `version` (the
//! plugin's own). There is deliberately no maximum: Zotero's
//! `strict_max_version` turned off plugins that still worked.
//!
//! Unknown top-level keys are ignored, so a newer manifest still loads, but
//! an unknown key under `[permissions]` is refused: it asks for something
//! this host cannot enforce, and running without it would be a silent grant.

use super::protocol::{AppRead, Permissions, ProjectRead, API_LEVEL};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::path::{Component, Path, PathBuf};

pub const FILE_NAME: &str = "lattice-plugin.toml";
/// The manifest format this host reads.
pub const SCHEMA: u32 = 1;
const MAX_BYTES: u64 = 64 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Runtime {
    /// A JavaScript file run by the Node that ships with Lattice.
    Node,
    /// A native executable per target triple.
    Exec,
    /// No process: the plugin only adds panels and title bar buttons
    /// (`since` level 2).
    None,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum InputKind {
    /// The command runs as soon as it is chosen.
    #[default]
    None,
    /// The palette asks for one line of text first.
    Text,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub struct CommandInput {
    #[serde(default)]
    pub kind: InputKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placeholder: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub struct CommandSpec {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default)]
    pub input: CommandInput,
}

/// Where a panel opens the first time, before the writer moves it
/// (`since` level 2).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Place {
    Left,
    #[default]
    Right,
    Bottom,
}

/// `[[panels]]`: a page of the plugin's folder shown in a panel that docks,
/// floats, hides and saves with the layout (`since` level 2).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub struct PanelSpec {
    pub id: String,
    pub title: String,
    /// A Lucide icon name (`gauge`); one Lattice does not know draws as a
    /// puzzle piece.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// The page, an `.html` file relative to the plugin folder.
    pub entry: String,
    #[serde(default)]
    pub place: Place,
}

/// `[[titlebar]]`: a button at the title bar's right end that opens one of
/// the plugin's panels or runs one of its commands (`since` level 2). Each
/// is a place in the interface map, so the writer can hide it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub struct TitlebarButton {
    pub id: String,
    pub icon: String,
    pub tooltip: String,
    /// The id of the panel it opens; exactly one of `opens` and `command`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opens: Option<String>,
    /// The id of the command it runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
}

/// `[permissions]` as written: kebab-case, every key known.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct ManifestPermissions {
    /// `"context"` and/or `"bibliography"`.
    #[serde(default)]
    pub project_read: Vec<String>,
    #[serde(default)]
    pub network_local: Vec<u16>,
    #[serde(default)]
    pub network: Vec<String>,
    #[serde(default)]
    pub secrets: Vec<String>,
    /// `"build-status"`, `"agent-usage"`: app data the plugin's panels read.
    #[serde(default)]
    pub app_read: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub struct Manifest {
    pub schema: u32,
    /// Reverse-domain and unique: `dev.knightnemo.zotero-search`.
    pub id: String,
    pub name: String,
    pub version: String,
    /// The lowest host API level the plugin needs.
    pub api: u32,
    /// An SPDX identifier.
    pub license: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    pub runtime: Runtime,
    /// `node`: the JavaScript entry point, relative to the plugin folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub main: Option<String>,
    /// `exec`: the executable per Rust target triple
    /// (`aarch64-apple-darwin`), relative to the plugin folder.
    #[serde(default)]
    pub targets: BTreeMap<String, String>,
    #[serde(default)]
    pub permissions: ManifestPermissions,
    #[serde(default)]
    pub commands: Vec<CommandSpec>,
    /// Panels (`since` level 2; needs `api = 2`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub panels: Vec<PanelSpec>,
    /// Title bar buttons (`since` level 2; needs `api = 2`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub titlebar: Vec<TitlebarButton>,
}

/// SPDX identifiers accepted for a plugin installed from a URL, after Zed's
/// extension licence list. A folder installed while developing a plugin may
/// carry any licence.
pub const ACCEPTED_LICENSES: &[&str] = &[
    "0BSD",
    "Apache-2.0",
    "BSD-2-Clause",
    "BSD-3-Clause",
    "BSL-1.0",
    "GPL-3.0",
    "GPL-3.0-only",
    "GPL-3.0-or-later",
    "ISC",
    "LGPL-3.0",
    "LGPL-3.0-only",
    "LGPL-3.0-or-later",
    "MIT",
    "MPL-2.0",
    "Unlicense",
    "Zlib",
];

impl Manifest {
    /// The permissions in the protocol's shape; only valid after [`read`].
    pub fn permissions(&self) -> Permissions {
        let p = &self.permissions;
        let read = |name: &String| match name.as_str() {
            "context" => Some(ProjectRead::Context),
            "bibliography" => Some(ProjectRead::Bibliography),
            _ => None,
        };
        let mut project_read: Vec<_> = p.project_read.iter().filter_map(read).collect();
        project_read.sort();
        project_read.dedup();
        let mut app_read: Vec<_> = p.app_read.iter().filter_map(|n| AppRead::parse(n)).collect();
        app_read.sort();
        app_read.dedup();
        Permissions {
            project_read,
            app_read,
            network_local: sorted(&p.network_local),
            network: sorted(
                &p.network
                    .iter()
                    .map(|o| normalize_origin(o).unwrap_or_default())
                    .collect::<Vec<_>>(),
            ),
            secrets: sorted(&p.secrets),
        }
    }

    pub fn command(&self, id: &str) -> Option<&CommandSpec> {
        self.commands.iter().find(|c| c.id == id)
    }

    pub fn panel(&self, id: &str) -> Option<&PanelSpec> {
        self.panels.iter().find(|p| p.id == id)
    }

    /// The file the runtime starts: the entry script for `node`, the
    /// executable for `exec` on this machine.
    pub fn entry(&self, root: &Path) -> Result<PathBuf, String> {
        let relative = match self.runtime {
            Runtime::None => return Err("This plugin runs no process.".into()),
            Runtime::Node => self.main.as_deref().ok_or("The manifest has no `main`.")?,
            Runtime::Exec => {
                self.targets.get(current_target()).map(String::as_str).ok_or_else(|| {
                    format!("This plugin has no executable for {}.", current_target())
                })?
            }
        };
        inside(root, relative)
    }
}

fn sorted<T: Ord + Clone>(values: &[T]) -> Vec<T> {
    let mut values = values.to_vec();
    values.sort();
    values.dedup();
    values
}

/// The Rust target triple Lattice was built for.
pub fn current_target() -> &'static str {
    match (std::env::consts::ARCH, std::env::consts::OS) {
        ("aarch64", "macos") => "aarch64-apple-darwin",
        ("x86_64", "macos") => "x86_64-apple-darwin",
        ("x86_64", "linux") => "x86_64-unknown-linux-gnu",
        ("aarch64", "linux") => "aarch64-unknown-linux-gnu",
        ("x86_64", "windows") => "x86_64-pc-windows-msvc",
        ("aarch64", "windows") => "aarch64-pc-windows-msvc",
        _ => "unknown",
    }
}

/// Read and check the manifest in the plugin folder `root`.
pub fn read(root: &Path) -> Result<Manifest, String> {
    let path = root.join(FILE_NAME);
    let size = std::fs::metadata(&path).map_err(|e| format!("Cannot read {FILE_NAME}: {e}"))?.len();
    if size > MAX_BYTES {
        return Err(format!("{FILE_NAME} is larger than 64 KiB."));
    }
    let text =
        std::fs::read_to_string(&path).map_err(|e| format!("Cannot read {FILE_NAME}: {e}"))?;
    let manifest = parse(&text)?;
    if manifest.runtime != Runtime::None {
        manifest.entry(root)?;
    }
    for panel in &manifest.panels {
        let page = inside(root, &panel.entry)?;
        if !is_html(&page) {
            return Err(format!("The panel `{}`'s entry must be an .html file.", panel.id));
        }
    }
    Ok(manifest)
}

/// Parse and check a manifest's text, without looking at the folder.
pub fn parse(text: &str) -> Result<Manifest, String> {
    let manifest: Manifest =
        toml::from_str(text).map_err(|e| format!("Invalid {FILE_NAME}: {e}"))?;
    validate(&manifest)?;
    Ok(manifest)
}

fn validate(m: &Manifest) -> Result<(), String> {
    if m.schema != SCHEMA {
        return Err(format!("This plugin's manifest format ({}) needs a newer Lattice.", m.schema));
    }
    if m.api == 0 || m.api > API_LEVEL {
        return Err(format!(
            "This plugin needs plugin API level {}; this Lattice has {API_LEVEL}.",
            m.api
        ));
    }
    if !valid_plugin_id(&m.id) {
        return Err("The plugin id must be reverse-domain, like dev.example.my-plugin.".into());
    }
    text_field("name", &m.name, 80)?;
    text_field("version", &m.version, 40)?;
    text_field("license", &m.license, 80)?;
    if let Some(description) = &m.description {
        text_field("description", description, 500)?;
    }
    if let Some(repository) = &m.repository {
        if !repository.starts_with("https://") {
            return Err("`repository` must be an https URL.".into());
        }
    }
    match m.runtime {
        Runtime::Node if m.main.is_none() => return Err("A node plugin needs `main`.".into()),
        Runtime::Exec if m.targets.is_empty() => {
            return Err("An exec plugin needs `[targets]`.".into())
        }
        Runtime::None if m.api < 2 => {
            return Err("`runtime = \"none\"` needs `api = 2` or later.".into())
        }
        Runtime::None if !m.commands.is_empty() => {
            return Err("A plugin with no process has no commands.".into())
        }
        _ => {}
    }
    validate_permissions(&m.permissions, m.api)?;
    if m.commands.len() > 32 {
        return Err("A plugin declares at most 32 commands.".into());
    }
    if m.commands.is_empty() && m.panels.is_empty() {
        return Err("A plugin declares a command or a panel.".into());
    }
    let mut ids = HashSet::new();
    for command in &m.commands {
        if !valid_name(&command.id, 40) || !ids.insert(command.id.as_str()) {
            return Err(format!("Invalid or repeated command id `{}`.", command.id));
        }
        text_field("command title", &command.title, 80)?;
    }
    validate_surfaces(m)
}

/// `[[panels]]` and `[[titlebar]]`: level 2, and each button names a panel
/// or command the plugin has, so none is drawn that cannot act.
fn validate_surfaces(m: &Manifest) -> Result<(), String> {
    if (!m.panels.is_empty() || !m.titlebar.is_empty()) && m.api < 2 {
        return Err("`[[panels]]` and `[[titlebar]]` need `api = 2` or later.".into());
    }
    if m.panels.len() > 8 || m.titlebar.len() > 8 {
        return Err("A plugin declares at most 8 panels and 8 title bar buttons.".into());
    }
    let mut panels = HashSet::new();
    for panel in &m.panels {
        if !valid_name(&panel.id, 40) || !panels.insert(panel.id.as_str()) {
            return Err(format!("Invalid or repeated panel id `{}`.", panel.id));
        }
        text_field("panel title", &panel.title, 60)?;
        if let Some(icon) = &panel.icon {
            if !valid_name(icon, 40) {
                return Err(format!("`{icon}` is not an icon name like `gauge`."));
            }
        }
        if !panel.entry.ends_with(".html") && !panel.entry.ends_with(".htm") {
            return Err(format!("The panel `{}`'s entry must be an .html file.", panel.id));
        }
    }
    let mut buttons = HashSet::new();
    for button in &m.titlebar {
        if !valid_name(&button.id, 40) || !buttons.insert(button.id.as_str()) {
            return Err(format!("Invalid or repeated title bar button id `{}`.", button.id));
        }
        text_field("tooltip", &button.tooltip, 80)?;
        if !valid_name(&button.icon, 40) {
            return Err(format!("`{}` is not an icon name like `gauge`.", button.icon));
        }
        match (&button.opens, &button.command) {
            (Some(panel), None) if m.panel(panel).is_some() => {}
            (None, Some(command)) if m.command(command).is_some() => {}
            (Some(_), None) => {
                return Err(format!("The button `{}` opens a panel the plugin lacks.", button.id))
            }
            (None, Some(_)) => {
                return Err(format!("The button `{}` runs a command the plugin lacks.", button.id))
            }
            _ => {
                return Err(format!(
                    "The button `{}` sets exactly one of `opens` and `command`.",
                    button.id
                ))
            }
        }
    }
    Ok(())
}

fn is_html(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("html") || e.eq_ignore_ascii_case("htm"))
}

fn validate_permissions(p: &ManifestPermissions, api: u32) -> Result<(), String> {
    if !p.app_read.is_empty() && api < 2 {
        return Err("`app-read` needs `api = 2` or later.".into());
    }
    for read in &p.app_read {
        if AppRead::parse(read).is_none() {
            return Err(format!("Unknown `app-read` value `{read}`."));
        }
    }
    for read in &p.project_read {
        match read.as_str() {
            "context" | "bibliography" => {}
            "files" => {
                return Err("`project-read = files` is not available yet: plugin API level 1 grants `context` and `bibliography`.".into())
            }
            other => return Err(format!("Unknown `project-read` value `{other}`.")),
        }
    }
    if p.network_local.len() > 8 || p.network_local.contains(&0) {
        return Err("`network-local` lists at most 8 ports, each 1 to 65535.".into());
    }
    if p.network.len() > 16 {
        return Err("`network` lists at most 16 origins.".into());
    }
    for origin in &p.network {
        normalize_origin(origin).ok_or_else(|| {
            format!("`{origin}` is not an origin like https://api.example.org (http only for localhost).")
        })?;
    }
    if p.secrets.len() > 8 || !p.secrets.iter().all(|s| valid_name(s, 40)) {
        return Err(
            "`secrets` lists at most 8 names of lowercase letters, digits and dashes.".into()
        );
    }
    Ok(())
}

/// `origin` as `scheme://host[:port]`: https, or http to a loopback host.
pub(crate) fn normalize_origin(origin: &str) -> Option<String> {
    let url = url::Url::parse(origin).ok()?;
    let bare = url.path() == "/"
        && url.query().is_none()
        && url.fragment().is_none()
        && url.username().is_empty();
    let loopback = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    let scheme_ok = url.scheme() == "https" || (url.scheme() == "http" && loopback);
    (bare && scheme_ok && url.host().is_some()).then(|| url.origin().ascii_serialization())
}

fn text_field(name: &str, value: &str, max: usize) -> Result<(), String> {
    if value.trim().is_empty() || value.chars().count() > max || value.chars().any(char::is_control)
    {
        return Err(format!("`{name}` must be 1 to {max} characters of text."));
    }
    Ok(())
}

pub fn valid_plugin_id(id: &str) -> bool {
    id.len() <= 100
        && id.split('.').count() >= 2
        && id.split('.').all(|part| valid_name(part, 63) && !part.starts_with('-'))
}

fn valid_name(name: &str, max: usize) -> bool {
    !name.is_empty()
        && name.len() <= max
        && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// `relative` under `root`, which must exist and stay inside it after
/// symlinks are resolved.
pub(crate) fn inside(root: &Path, relative: &str) -> Result<PathBuf, String> {
    let path = Path::new(relative);
    if relative.is_empty() || !path.components().all(|c| matches!(c, Component::Normal(_))) {
        return Err(format!("`{relative}` must be a path inside the plugin folder."));
    }
    let root = root.canonicalize().map_err(|e| format!("Cannot open the plugin folder: {e}"))?;
    let resolved = root
        .join(path)
        .canonicalize()
        .map_err(|_| format!("The plugin has no file `{relative}`."))?;
    if !resolved.starts_with(&root) || !resolved.is_file() {
        return Err(format!("`{relative}` must be a file inside the plugin folder."));
    }
    Ok(resolved)
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) const HELLO: &str = r#"
        schema = 1
        id = "dev.lattice.hello"
        name = "Hello"
        version = "0.1.0"
        api = 1
        license = "MIT"
        runtime = "node"
        main = "main.js"
        future-key = "ignored"

        [permissions]
        project-read = ["bibliography", "context"]
        network-local = [23119]
        network = ["https://api.crossref.org/"]

        [[commands]]
        id = "greet"
        title = "Say hello"
        input = { kind = "text", placeholder = "Name" }
    "#;

    #[test]
    fn reads_a_manifest_and_normalizes_its_permissions() {
        let manifest = parse(HELLO).unwrap();
        assert_eq!(manifest.commands[0].input.kind, InputKind::Text);
        let permissions = manifest.permissions();
        assert_eq!(permissions.project_read, [ProjectRead::Context, ProjectRead::Bibliography]);
        assert_eq!(permissions.network, ["https://api.crossref.org"]);
    }

    #[test]
    fn refuses_what_level_one_cannot_enforce() {
        let with = |from: &str, to: &str| parse(&HELLO.replace(from, to)).unwrap_err();
        assert!(with("\"context\"]", "\"files\"]").contains("not available yet"));
        assert!(
            with("network-local", "camera = true\n        network-local").contains("unknown field")
        );
        assert!(
            with("https://api.crossref.org/", "http://api.crossref.org").contains("not an origin")
        );
        assert!(with("https://api.crossref.org/", "https://api.crossref.org/v1")
            .contains("not an origin"));
        assert!(with("api = 1", "api = 3").contains("API level 3"));
        assert!(with("schema = 1", "schema = 2").contains("newer Lattice"));
        assert!(with("dev.lattice.hello", "hello").contains("reverse-domain"));
        assert!(with("id = \"greet\"", "id = \"Greet\"").contains("command id"));
    }

    /// A level 2 panel plugin: no process, a panel, a button that opens it.
    const PANEL: &str = r#"
        schema = 1
        id = "dev.lattice.panel"
        name = "Panel"
        version = "0.1.0"
        api = 2
        license = "MIT"
        runtime = "none"

        [permissions]
        app-read = ["build-status"]
        network = ["https://api.example.org"]

        [[panels]]
        id = "status"
        title = "Status"
        icon = "gauge"
        entry = "panel.html"
        place = "left"

        [[titlebar]]
        id = "open"
        icon = "gauge"
        tooltip = "Open status"
        opens = "status"
    "#;

    #[test]
    fn reads_a_panel_plugin_with_no_process() {
        let manifest = parse(PANEL).unwrap();
        assert_eq!(manifest.runtime, Runtime::None);
        assert_eq!(manifest.panels[0].place, Place::Left);
        assert_eq!(manifest.titlebar[0].opens.as_deref(), Some("status"));
        assert_eq!(manifest.permissions().app_read, [AppRead::BuildStatus]);
        // Without a place a panel opens on the right.
        let default = parse(&PANEL.replace("place = \"left\"", "")).unwrap();
        assert_eq!(default.panels[0].place, Place::Right);
    }

    #[test]
    fn level_two_surfaces_need_level_two_and_must_be_able_to_act() {
        let with = |from: &str, to: &str| parse(&PANEL.replace(from, to)).unwrap_err();
        assert!(with("api = 2", "api = 1").contains("api = 2"));
        assert!(with("opens = \"status\"", "opens = \"nope\"").contains("a panel the plugin lacks"));
        assert!(with("opens = \"status\"", "command = \"run\"").contains("a command the plugin lacks"));
        assert!(with("opens = \"status\"", "").contains("exactly one"));
        assert!(with("\"build-status\"", "\"secrets\"").contains("Unknown `app-read`"));
        assert!(with("panel.html", "panel.js").contains(".html"));
        assert!(with("icon = \"gauge\"\n        entry", "icon = \"../x\"\n        entry")
            .contains("icon name"));
        // A plugin with neither a command nor a panel does nothing.
        let nothing = PANEL
            .split("[[panels]]")
            .next()
            .unwrap()
            .to_string();
        assert!(parse(&nothing).unwrap_err().contains("a command or a panel"));
    }

    #[test]
    fn a_panel_page_stays_inside_the_plugin_folder() {
        let root = crate::test_support::TempDir::new("plugin-panel-manifest");
        root.write(FILE_NAME, PANEL.replace("panel.html", "../panel.html"));
        assert!(read(&root).unwrap_err().contains("inside the plugin folder"));
        root.write(FILE_NAME, PANEL);
        assert!(read(&root).unwrap_err().contains("no file `panel.html`"));
        root.write("panel.html", "<!doctype html>");
        assert!(read(&root).is_ok());
    }

    #[test]
    fn loopback_http_is_an_origin_but_remote_http_is_not() {
        assert_eq!(
            normalize_origin("http://127.0.0.1:23119").as_deref(),
            Some("http://127.0.0.1:23119")
        );
        assert_eq!(normalize_origin("http://example.org"), None);
    }

    #[test]
    fn the_entry_point_stays_inside_the_plugin_folder() {
        let root = crate::test_support::TempDir::new("plugin-manifest");
        root.write(FILE_NAME, HELLO.replace("main.js", "../main.js"));
        root.write("main.js", "");
        assert!(read(&root).unwrap_err().contains("inside the plugin folder"));
        root.write(FILE_NAME, HELLO);
        assert!(read(&root).is_ok());
        #[cfg(unix)]
        {
            let outside = crate::test_support::TempDir::new("plugin-outside");
            let target = outside.write("evil.js", "");
            std::fs::remove_file(root.join("main.js")).unwrap();
            crate::test_support::symlink(&target, root.join("main.js")).unwrap();
            assert!(read(&root).unwrap_err().contains("inside the plugin folder"));
        }
    }
}
