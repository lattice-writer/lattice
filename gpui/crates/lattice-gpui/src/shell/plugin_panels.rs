//! Plugin panels and title bar buttons in the window (docs/plugins.md,
//! "Panels"): the panel a layout's `plugin-panel` view stands for, opening
//! and toggling one where its manifest puts it, what the app tells a panel's
//! page, and the buttons the title bar draws for the plugins that name them.
//!
//! Which panels and buttons exist is lattice-core's answer
//! ([`PluginHost::panels`], [`PluginHost::titlebar_buttons`]), read with the
//! palette's commands; nothing here reads a project folder.

use std::sync::Arc;

use gpui::{AnyElement, App, AppContext as _, Context, IntoElement as _, Window};
use gpui_kit::component::dock::{BasePanelView, panel_handle};
use lattice_core::plugins::manifest::{Place, TitlebarButton};
use lattice_i18n::t;
use lattice_settings::interface::plugin_button_id;
use lattice_ui::components::{IconButton, Surface};
use serde_json::json;
use trellis::model::{Params, ViewRecord};

use super::{Shell, trellis_layout::param};
use crate::{
    build_panel::ChipState,
    notices,
    plugin_panel::{PluginPanel, Snapshot, VIEW_KIND, icon_of, plugin_entry, view_id},
};

impl Shell {
    /// What a panel's page may be told of the app, read now.
    pub(crate) fn panel_snapshot(&self, project: bool, cx: &App) -> Snapshot {
        let (state, errors, took) = match self.build_panel.read(cx).chip() {
            ChipState::Idle => ("idle", 0, None),
            ChipState::Running(elapsed) => ("running", 0, Some(elapsed)),
            ChipState::Succeeded(took) => ("succeeded", 0, Some(took)),
            ChipState::Failed(errors) => ("failed", errors, None),
        };
        Snapshot {
            project: if project {
                self.plugin_project(cx)
            } else {
                None
            },
            build: json!({
                "state": state,
                "errors": errors,
                "durationMs": took.map(|took| took.as_millis() as u64),
            }),
            // What the Agent page last reported from the runtime's own cache;
            // nothing asks the runtime to refresh it.
            usage: crate::agent::usage::read(cx),
        }
    }

    /// The panel for a layout's `plugin-panel` view: always one, so a saved
    /// layout naming a plugin that is gone shows its placeholder instead of
    /// losing the view.
    pub(crate) fn plugin_panel_for(
        &mut self,
        record: &ViewRecord,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Arc<dyn BasePanelView> {
        let (plugin, panel) = (param(record, "plugin"), param(record, "panel"));
        let entry = plugin_entry(&plugin, &panel, cx);
        let shell = cx.entity().downgrade();
        panel_handle(cx.new(|cx| PluginPanel::new(shell, plugin, panel, entry, window, cx)))
    }

    fn plugin_view(&self, plugin: &str, panel: &str, cx: &mut Context<Self>) -> Option<String> {
        let place = plugin_entry(plugin, panel, cx)?.place;
        Some(
            match place {
                Place::Left => "plugin-left",
                Place::Right => "plugin-right",
                Place::Bottom => "plugin-bottom",
            }
            .to_string(),
        )
    }

    /// Bring panel `panel` of `plugin` on screen, where its manifest's place
    /// puts it when the layout holds no such panel.
    pub(crate) fn show_plugin_panel(
        &mut self,
        plugin: &str,
        panel: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(home) = self.plugin_view(plugin, panel, cx) else {
            notices::warning(t!("This plugin’s panel is not available"), cx);
            return;
        };
        let mut params = Params::new();
        params.insert("plugin".into(), plugin.into());
        params.insert("panel".into(), panel.into());
        let id = view_id(plugin, panel);
        self.show_view_as(&id, &home, Some((VIEW_KIND, params)), true, window, cx);
    }

    /// Take panel `panel` of `plugin` out of the layout, as its plugin is
    /// removed: no hidden view is left to bring back as a placeholder.
    pub(crate) fn close_plugin_panel(&mut self, plugin: &str, panel: &str, cx: &mut Context<Self>) {
        let id = view_id(plugin, panel);
        self.engine_do(cx, |engine| engine.close(&id));
    }

    /// The Panels menu's and the title bar's toggle: hide a panel on screen,
    /// bring any other forward.
    pub(crate) fn toggle_plugin_panel(
        &mut self,
        plugin: &str,
        panel: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = view_id(plugin, panel);
        if self.view_on_screen(&id, cx) {
            self.hide_view(&id, cx);
        } else {
            self.show_plugin_panel(plugin, panel, window, cx);
        }
    }

    /// A title bar button pressed: its panel toggles, or its command starts
    /// in the palette, as choosing it there would.
    pub(crate) fn press_plugin_button(
        &mut self,
        plugin: &str,
        button: &TitlebarButton,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(panel) = &button.opens {
            self.toggle_plugin_panel(plugin, panel, window, cx);
        } else if let Some(command) = &button.command {
            let found = crate::plugins::commands(cx)
                .iter()
                .find(|row| row.plugin_id == plugin && &row.command_id == command)
                .cloned();
            match found {
                Some(command) => self.open_plugin_command(command, window, cx),
                None => notices::warning(t!("This plugin’s command is not available"), cx),
            }
        }
    }

    /// The buttons plugins add to the title bar, minus those the interface
    /// config hides.
    pub(crate) fn plugin_titlebar_buttons(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let weak = cx.entity().downgrade();
        crate::plugins::buttons(cx)
            .iter()
            .filter(|entry| {
                !crate::interface::is_hidden(
                    &plugin_button_id(&entry.plugin_id, &entry.button.id),
                    cx,
                )
            })
            .map(|entry| {
                let (plugin, button) = (entry.plugin_id.clone(), entry.button.clone());
                let weak = weak.clone();
                IconButton::new(
                    format!("plugin-button-{}-{}", entry.plugin_id, entry.button.id),
                    icon_of(Some(&entry.button.icon)),
                )
                .surface(Surface::Titlebar)
                .tooltip(entry.button.tooltip.clone())
                .on_click(move |_, window, cx| {
                    let (plugin, button) = (plugin.clone(), button.clone());
                    weak.update(cx, |shell, cx| {
                        shell.press_plugin_button(&plugin, &button, window, cx)
                    })
                    .ok();
                })
                .into_any_element()
            })
            .collect()
    }
}
