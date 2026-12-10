//! How the page looks beyond what the bridge's `host:theme` carries: its
//! ground before it draws, the Agent's font size as a page zoom, and the
//! accent and translucency the host theme snapshot reads.

use gpui::{App, Context};
use lattice_ui::{
    ActiveLattice as _,
    palette::{Accent, Palette},
};
use serde_json::{Value, json};

use super::{SurfaceEvent, SurfaceKind, SynaraSurface};

impl SynaraSurface {
    /// Settings changed: draw the page at the Agent's font size, and move
    /// the panel's minimum with the composer it was measured from.
    pub(super) fn follow_font_size(&mut self, cx: &mut Context<Self>) {
        let zoom = font_zoom(self.kind, cx);
        if zoom == self.font_zoom {
            return;
        }
        self.font_zoom = zoom;
        if let Some(island) = &self.island {
            island.update(cx, |island, cx| island.set_page_zoom(f64::from(zoom), cx));
        }
        if let Some(width) = self.minimum_width {
            cx.emit(SurfaceEvent::MinimumWidth(width * zoom));
        }
    }

    pub(super) fn push_appearance(&mut self, cx: &mut Context<Self>) {
        let next = appearance(cx);
        if next != self.appearance {
            self.appearance = next.clone();
            self.post("agent:appearance", next, cx);
        }
    }
}

/// The page's ground before it draws: the Agent panel's side-panel surface, the Git
/// workspace's tool surface (`trellis.css`'s `.trellis-agent-host`,
/// `.trellis-tool-host`) or Settings' page (`.settings-content`), so a load
/// never flashes another colour.
pub(super) fn ground(kind: SurfaceKind) -> fn(&Palette) -> gpui::Hsla {
    match kind {
        SurfaceKind::Agent => |palette| palette.side_panel,
        SurfaceKind::Git => |palette| palette.input,
        SurfaceKind::Settings => |palette| palette.panel,
    }
}

/// The page zoom for a surface: the Agent's font size for the Agent's own
/// page (the panel and its separate window share it), natural elsewhere.
pub(super) fn font_zoom(kind: SurfaceKind, cx: &App) -> f32 {
    match kind {
        SurfaceKind::Agent => {
            lattice_settings::agent_font_zoom(crate::settings::get(cx).appearance.agent_font_size)
        }
        SurfaceKind::Git | SurfaceKind::Settings => 1.,
    }
}

/// What the page needs of the appearance beyond the root element's
/// attributes: the accent as the writer chose it (a preset's name, or the
/// custom colour as `#rrggbb`) and the window's translucency, which the
/// host theme snapshot carries (`agent-host-theme.ts`).
pub(super) fn appearance(cx: &App) -> Value {
    let palette = cx.palette();
    let accent = match palette.accent_preset {
        Accent::Graphite => "graphite".to_string(),
        Accent::Blue => "blue".to_string(),
        Accent::Purple => "purple".to_string(),
        Accent::Pink => "pink".to_string(),
        Accent::Orange => "orange".to_string(),
        Accent::Green => "green".to_string(),
        Accent::Teal => "teal".to_string(),
        Accent::Custom(rgb) => format!("#{:06x}", rgb & 0xff_ffff),
        // The theme's accent as the colour the page shows, or Graphite.
        Accent::Theme => match palette.themed.as_ref().and_then(|themed| themed.accent) {
            Some(accent) => format!("#{:06x}", accent.rgb),
            None => "graphite".to_string(),
        },
    };
    let translucency = match crate::settings::get(cx).appearance.translucency {
        lattice_settings::Translucency::Off => "off",
        lattice_settings::Translucency::Subtle => "subtle",
        lattice_settings::Translucency::Strong => "strong",
    };
    json!({
        "accent": accent,
        "translucency": translucency,
        "translucent": crate::window_material::backing(cx) == crate::window_material::Backing::Translucent,
    })
}
