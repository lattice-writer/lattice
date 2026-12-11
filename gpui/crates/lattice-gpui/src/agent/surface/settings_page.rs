//! Settings' page on the `settings` surface: the Synara section Settings
//! shows (Providers, MCP, Skills, Usage and Archived share the one page),
//! Settings' insets for it, and the places on it Settings reveals. MCP's
//! page also holds the app's own MCP host section, under the connections.

use gpui::{App, Window};
use serde_json::{Value, json};

use super::{SurfaceKind, SynaraSurface};

impl SynaraSurface {
    /// Settings' insets, compact while the dialog is in its narrow form, and
    /// the Synara page on screen with its tab's label. The page switches
    /// sections in its loaded frame (`synara-settings-pane.tsx`).
    pub fn set_settings_layout(
        &mut self,
        compact: bool,
        section: &'static str,
        label: String,
        cx: &mut App,
    ) {
        let next = (section, label);
        if compact != self.settings_compact || next != self.settings_section {
            self.settings_compact = compact;
            self.settings_section = next;
            self.post_settings_layout(cx);
            self.sync_active(cx);
        }
    }

    pub(super) fn post_settings_layout(&self, cx: &mut App) {
        let (section, label) = &self.settings_section;
        self.post(
            "agent:settings-layout",
            json!({ "compact": self.settings_compact, "section": section, "label": label }),
            cx,
        );
    }

    /// The Synara settings section Settings shows (`providers`,
    /// `integrations`, `skills`, `usage`).
    pub fn settings_section(&self) -> &'static str {
        self.settings_section.0
    }

    /// Open and reveal a place on Settings › Providers.
    pub fn reveal_setting(&self, target: &str, cx: &mut App) {
        self.post("agent:settings-target", json!({ "target": target }), cx);
    }

    /// Reveal a row the page draws for the app (the MCP host's switch), as
    /// Settings search reveals a native row.
    pub fn reveal_row(&self, row: &str, cx: &mut App) {
        self.post("agent:settings-reveal", json!({ "row": row }), cx);
    }

    /// The MCP host as Settings › MCP's section shows it; unchanged, nothing
    /// is sent.
    pub fn set_mcp_host(&mut self, state: Value, cx: &mut App) {
        if state != self.mcp_host {
            self.mcp_host = state.clone();
            self.post("agent:mcp-host", state, cx);
        }
    }

    /// Build Settings' page now, hidden, while Settings is on one of the
    /// app's own pages: the writer's first click on Providers, MCP, Skills
    /// or Usage then takes a page that has loaded already. Nothing when the
    /// page is built, there is no project for it, or a spare is waiting.
    pub fn build_ahead(&self, window: &mut Window, cx: &mut App) {
        if self.kind != SurfaceKind::Settings || self.root.is_none() || self.shown {
            return;
        }
        let config = self
            .island
            .as_ref()
            .and_then(|island| island.read(cx).ahead_config());
        if let Some(config) = config {
            lattice_webview::prewarm(config, window, cx);
        }
    }

    /// Let go of the page built ahead, if nothing took it.
    pub fn drop_ahead(cx: &mut App) {
        lattice_webview::drop_spares(super::ENTRY, cx);
    }

    /// The page opens without a project: Settings › MCP, whose section of the
    /// app's own serves whichever project a window opens.
    pub(super) fn opens_without_project(&self) -> bool {
        self.kind == SurfaceKind::Settings && self.settings_section.0 == "integrations"
    }
}
