//! Plugin panels and title bar buttons (docs/plugins.md, "Panels"), end to
//! end: a folder plugin's panel opens from its title bar button into a webview
//! island served from its own folder, reads app data through the broker only
//! when its manifest declares it and the writer granted it, cannot reach an
//! origin it was not granted, shows a placeholder (never touching the window)
//! when its page throws or is missing, and its button hides and comes back
//! through the interface config. A project that carries its own manifest adds
//! nothing.

#![cfg(target_os = "macos")]

use std::{path::PathBuf, time::Duration};

use anyhow::Result;
use gpui::AsyncApp;
use lattice_settings::interface::{Actor, Setting, hide_target, plugin_button_id};
use serde_json::{Value, json};

use super::{Fixture, Steps};
use crate::{plugin_panel::PluginPanel, scenario::Run};

const OK_ID: &str = "dev.lattice.e2e-panel-ok";
const BAD_ID: &str = "dev.lattice.e2e-panel-bad";
const DEAD_ID: &str = "dev.lattice.e2e-panel-dead";

/// A panel that asks for the build state it declared, for the project it did
/// not declare, and for an origin it was not granted.
const OK_PAGE: &str = r#"<!doctype html><meta charset="utf-8"><title>ok</title>
<body style="background:var(--panel)"><div id="s">waiting</div>
<script>
window.__r = { build: null, context: null, fetch: null, escape: null };
lattice.subscribe("app.build-status", (v, e) => { window.__r.build = e ? { error: e.code } : v; });
lattice.read("project.context").then(v => { window.__r.context = { ok: true }; })
  .catch(e => { window.__r.context = { error: e.code }; });
fetch("https://example.org/").then(() => { window.__r.fetch = "reached"; })
  .catch(() => { window.__r.fetch = "blocked"; });
fetch("../outside.txt").then(r => { window.__r.escape = r.ok ? "reached" : "refused"; })
  .catch(() => { window.__r.escape = "refused"; });
</script>"#;

const BAD_PAGE: &str = r#"<!doctype html><meta charset="utf-8"><body>
<script>throw new Error("this page is broken");</script>"#;

impl Run {
    fn panel_plugin(&self, folder: &str, manifest: &str, page: Option<&str>) -> Result<PathBuf> {
        let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
        let dir = home.join("bench-plugins").join(folder);
        std::fs::create_dir_all(dir.join("panel"))?;
        std::fs::write(dir.join("lattice-plugin.toml"), manifest)?;
        std::fs::write(home.join("bench-plugins").join("outside.txt"), "outside")?;
        if let Some(page) = page {
            std::fs::write(dir.join("panel/index.html"), page)?;
        }
        Ok(dir)
    }

    fn manifest(id: &str, permissions: &str) -> String {
        format!(
            r#"schema = 1
id = "{id}"
name = "E2E panel"
version = "0.1.0"
api = 2
license = "MIT"
description = "A panel the scenario installs."
runtime = "none"

[permissions]
{permissions}

[[panels]]
id = "main"
title = "E2E panel"
icon = "gauge"
entry = "panel/index.html"
place = "right"

[[titlebar]]
id = "open"
icon = "gauge"
tooltip = "E2E panel"
opens = "main"
"#
        )
    }

    /// The plugin panel's view in the layout, as the shell holds it.
    fn plugin_panel_entity(
        &self,
        cx: &mut AsyncApp,
        plugin: &str,
    ) -> Option<gpui::Entity<PluginPanel>> {
        let id = crate::plugin_panel::view_id(plugin, "main");
        cx.update(|cx| {
            self.shell
                .read(cx)
                .panel_of_view(&id)
                .and_then(|panel| panel.view().downcast::<PluginPanel>().ok())
        })
    }

    async fn open_panel(&self, cx: &mut AsyncApp, plugin: &str) -> Result<()> {
        let plugin = plugin.to_string();
        self.with_window(cx, move |shell, window, cx| {
            shell.update(cx, |shell, cx| shell.show_plugin_panel(&plugin, "main", window, cx))
        })?;
        self.pause(cx, Duration::from_millis(1500)).await;
        Ok(())
    }

    async fn panel_result(&self, cx: &mut AsyncApp, plugin: &str) -> Value {
        for _ in 0..40 {
            if let Some(panel) = self.plugin_panel_entity(cx, plugin) {
                if let Some(island) = cx.update(|cx| panel.read(cx).island().cloned()) {
                    let value = self
                        .evaluate(cx, &island, "JSON.stringify(window.__r || null)")
                        .await;
                    if value.get("build").is_some_and(|b| !b.is_null()) {
                        return value;
                    }
                }
            }
            self.pause(cx, Duration::from_millis(250)).await;
        }
        Value::Null
    }

    async fn plugin_panels(&self, cx: &mut AsyncApp, steps: &mut Steps, fixture: &Fixture) -> Result<()> {
        let host = cx.update(crate::plugins::host);
        for id in [OK_ID, BAD_ID, DEAD_ID] {
            let _ = host.remove(id);
        }
        let ok = self.panel_plugin("e2e-panel-ok", &Self::manifest(OK_ID, "app-read = [\"build-status\"]"), Some(OK_PAGE))?;
        let bad = self.panel_plugin("e2e-panel-bad", &Self::manifest(BAD_ID, ""), Some(BAD_PAGE))?;
        let dead = self.panel_plugin("e2e-panel-dead", &Self::manifest(DEAD_ID, ""), None)?;
        for (dir, id) in [(&ok, OK_ID), (&bad, BAD_ID), (&dead, DEAD_ID)] {
            host.install_folder(dir).map_err(anyhow::Error::msg)?;
            host.set_enabled(id, true).map_err(anyhow::Error::msg)?;
        }
        cx.update(crate::plugins::refresh).await;
        self.pause(cx, Duration::from_millis(300)).await;

        // A project folder's own manifest adds no panel: only installed plugins do.
        let project_plugin = fixture.root.join("lattice-plugin.toml");
        std::fs::write(&project_plugin, Self::manifest("dev.lattice.e2e-from-project", ""))?;
        cx.update(crate::plugins::refresh).await;
        let from_project = cx.update(|cx| {
            crate::plugins::panels(cx)
                .iter()
                .any(|entry| entry.plugin_id == "dev.lattice.e2e-from-project")
        });
        let _ = std::fs::remove_file(&project_plugin);
        steps.check(
            "a project folder with its own plugin manifest adds no panel",
            !from_project,
            json!({ "listed": from_project }),
        );

        // The title bar button opens the panel, which reads its data.
        let button = cx.update(|cx| {
            crate::plugins::buttons(cx)
                .iter()
                .find(|entry| entry.plugin_id == OK_ID)
                .map(|entry| entry.button.clone())
        });
        steps.check(
            "an enabled plugin's title bar button is listed",
            button.is_some(),
            json!({ "button": button.as_ref().map(|b| b.id.clone()) }),
        );
        if let Some(button) = button {
            self.with_window(cx, move |shell, window, cx| {
                shell.update(cx, |shell, cx| shell.press_plugin_button(OK_ID, &button, window, cx))
            })?;
        }
        self.pause(cx, Duration::from_millis(1500)).await;
        let result = self.panel_result(cx, OK_ID).await;
        let build_state = result["build"]["state"].as_str().unwrap_or("").to_string();
        steps.check(
            "the panel opens from the title bar button, reads the build state it declared, is refused the project it did not, cannot fetch an origin it was not granted or a file outside its folder",
            ["idle", "running", "succeeded", "failed"].contains(&build_state.as_str())
                && result["context"]["error"] == "notDeclared"
                && result["fetch"] == "blocked"
                && result["escape"] != "reached",
            result.clone(),
        );
        self.snapshot(cx, "plugin-panel-open").await;

        // Hide and restore through the same toggle the title bar uses.
        self.with_window(cx, |shell, window, cx| {
            shell.update(cx, |shell, cx| shell.toggle_plugin_panel(OK_ID, "main", window, cx))
        })?;
        self.pause(cx, Duration::from_millis(400)).await;
        let hidden = cx.update(|cx| !self.shell.read(cx).view_on_screen(&crate::plugin_panel::view_id(OK_ID, "main"), cx));
        self.with_window(cx, |shell, window, cx| {
            shell.update(cx, |shell, cx| shell.toggle_plugin_panel(OK_ID, "main", window, cx))
        })?;
        self.pause(cx, Duration::from_millis(600)).await;
        let shown = cx.update(|cx| self.shell.read(cx).view_on_screen(&crate::plugin_panel::view_id(OK_ID, "main"), cx));
        steps.check(
            "a panel's button hides it and brings it back",
            hidden && shown,
            json!({ "hidden": hidden, "shown": shown }),
        );

        // Failures stay in the panel.
        self.open_panel(cx, BAD_ID).await?;
        self.open_panel(cx, DEAD_ID).await?;
        self.pause(cx, Duration::from_millis(1500)).await;
        let states: Vec<(bool, bool)> = [BAD_ID, DEAD_ID]
            .iter()
            .map(|id| {
                self.plugin_panel_entity(cx, id)
                    .map(|panel| cx.update(|cx| (panel.read(cx).is_failed(), panel.read(cx).is_running())))
                    .unwrap_or((false, false))
            })
            .collect();
        self.snapshot(cx, "plugin-panel-failed").await;
        let alive = self.with_window(cx, |_, window, _| window.viewport_size().width > gpui::px(0.)).unwrap_or(false);
        steps.check(
            "a page that throws and a panel whose page is missing show a placeholder, and the window carries on",
            states[0].0 && states[1].0 && alive,
            json!({ "throws": states[0], "missing": states[1], "window": alive }),
        );

        // The button is an anchor the interface config can hide, and Undo returns it.
        let anchor = plugin_button_id(OK_ID, "open");
        let count = |cx: &mut AsyncApp| {
            cx.update(|cx| {
                crate::plugins::buttons(cx)
                    .iter()
                    .filter(|e| e.plugin_id == OK_ID && !crate::interface::is_hidden(&plugin_button_id(&e.plugin_id, &e.button.id), cx))
                    .count()
            })
        };
        let before = count(cx);
        cx.update(|cx| {
            crate::interface::edit(Actor::Settings, vec![(hide_target(&anchor), Setting::Hidden(true))], cx)
        });
        self.settle_titlebar(cx).await?;
        let hidden_count = count(cx);
        cx.update(|cx| crate::interface::undo(cx));
        self.settle_titlebar(cx).await?;
        let back = count(cx);
        steps.check(
            "the plugin's title bar button can be hidden in the interface config and Undo brings it back",
            before == 1 && hidden_count == 0 && back == 1,
            json!({ "before": before, "hidden": hidden_count, "back": back }),
        );

        for id in [OK_ID, BAD_ID, DEAD_ID] {
            let _ = host.remove(id);
        }
        cx.update(crate::plugins::refresh).await;
        Ok(())
    }
}

/// This file's registration as the e2e module `plugin_panels` (`registry.rs`).
pub(super) const MODULE: super::registry::Module = super::registry::Module {
    after: super::registry::After::Repair,
    rank: 112,
    needs: &[],
    setup: false,
    covers: &[
        "gpui/crates/lattice-gpui/src/plugin_panel.rs",
        "gpui/crates/lattice-gpui/src/shell/plugin_panels.rs",
        "gpui/crates/lattice-webview/",
        "src-tauri/lattice-core/src/plugins/",
    ],
    run: |run, cx, steps, fixture| Box::pin(run.plugin_panels(cx, steps, fixture)),
};
