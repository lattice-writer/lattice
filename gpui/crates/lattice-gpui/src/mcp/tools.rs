//! The tools this app serves: the shared registry (`lattice_mcp::tools`) and
//! the six that only its windows can perform.
//!
//! The app tools read and change Lattice itself and the panel tools write a
//! panel into its window, so they answer [`Answer::Host`] and the host performs them
//! ([`Native`]); an app without those windows (the classic one) serves the
//! shared 19 alone, and its agents are not told of the rest.
//!
//! [`interface`]'s four tools are no longer listed here: the Agent's panel
//! declares and calls them by name (`agent/surface/interface.rs`).

use std::sync::OnceLock;

use serde_json::Value;

pub use lattice_mcp::tools::*;

pub mod app;
pub mod interface;
pub mod panel;
pub mod project;

/// What an agent is told, after the shared instructions, of the app tools.
const APP_PARAGRAPH: &str = "To change Lattice's look, settings or window as the user asks, or to compile, call app_map for the ids, then app_change; the user takes each change back in Settings > Appearance > Interface. Do not edit Lattice's settings files for this.";

/// What an agent is told of the panel tools.
const PANEL_PARAGRAPH: &str = "To add something of the user's own to Lattice, such as a panel on the left or a title bar button, call panel_create; its reply carries a picture and the page's console errors, and panel_update fixes what they show.";

/// What an agent is told of opening a project.
const PROJECT_PARAGRAPH: &str = "To work on a project that is not open in Lattice, call open_project with its name or folder, then pass the folder it answers as `project` in later calls.";

/// The catalog this app serves: 19 shared tools and 6 of its own.
pub fn catalog() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(|| {
        Catalog::shared()
            .with(app::TOOLS, APP_PARAGRAPH)
            .with(panel::TOOLS, PANEL_PARAGRAPH)
            .with(project::TOOLS, PROJECT_PARAGRAPH)
    })
}

/// Every tool as `tools/list` answers it.
pub fn listed() -> Vec<Value> {
    catalog().listed()
}

/// Run the tool `name` as `arguments` asks it.
pub fn call(world: &World, name: &str, arguments: &Value) -> Result<Answer, String> {
    catalog().call(world, name, arguments)
}

/// A [`HostCall`] of this app, taken back out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Native {
    App(app::AppCall),
    /// The Agent panel's, which this catalog does not list.
    Interface(interface::InterfaceCall),
    Panel(panel::PanelCall),
    OpenProject(project::OpenCall),
}

impl Native {
    pub fn of(call: &HostCall) -> Option<Self> {
        match call.kind {
            app::KIND => call.payload().cloned().map(Self::App),
            interface::KIND => call.payload().cloned().map(Self::Interface),
            panel::KIND => call.payload().cloned().map(Self::Panel),
            project::KIND => call.payload().cloned().map(Self::OpenProject),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(tools: Vec<Value>) -> Vec<String> {
        tools
            .iter()
            .map(|tool| tool["name"].as_str().unwrap().to_string())
            .collect()
    }

    /// LATT-288, LATT-939 and LATT-1344: the native app serves the shared 19,
    /// its 5 app and panel tools and open_project; an app without windows is
    /// told of the 19 alone.
    #[test]
    fn the_native_catalog_adds_six_window_tools_to_the_shared_nineteen() {
        let shared = names(Catalog::shared().listed());
        let native = names(listed());
        assert_eq!((shared.len(), native.len()), (19, 25));
        assert!(shared.iter().all(|name| native.contains(name)));
        let added: Vec<_> = native
            .iter()
            .filter(|name| !shared.contains(name))
            .collect();
        assert_eq!(
            added,
            [
                "app_map",
                "app_change",
                "panel_create",
                "panel_update",
                "panel_remove",
                "open_project"
            ]
        );
    }

    /// The Mac's `initialize` text is the shared base, then the app and
    /// panel paragraphs, then the documentation link; the shared catalog
    /// alone says nothing of the window.
    #[test]
    fn the_instructions_are_assembled_for_the_host() {
        let native = catalog().instructions();
        let shared = Catalog::shared().instructions();
        let (app, panel) = (
            native.find(APP_PARAGRAPH).unwrap(),
            native.find(PANEL_PARAGRAPH).unwrap(),
        );
        assert!(app < panel);
        assert!(native.ends_with("/guide/zh-CN/)."));
        assert!(!shared.contains("app_map") && !shared.contains("panel_create"));
        assert!(shared.ends_with("/guide/zh-CN/)."));
    }
}
