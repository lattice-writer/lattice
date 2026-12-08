//! Settings' page on the `settings` surface: the Synara section Settings
//! shows (Providers, MCP, Skills, Usage and Archived share the one page),
//! Settings' insets for it, and the places on it Settings reveals.

use gpui::App;
use serde_json::json;

use super::SynaraSurface;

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
}
