//! Settings' AI pages, drawn in a Synara island inside the Settings dialog,
//! through a theme switch and a hibernation.
//!
//! The island lays the theme's ground under its page, whatever the theme was
//! when the page was first opened. The island lives as long as Settings, and
//! once kept the colour of the theme it was made in: opened in light,
//! switched to dark, the page area showed a white pane for as long as the
//! page loaded (about 240 ms) and for a frame after it was left. In light,
//! Settings opens on 模型 (the island is made, or was by an earlier module);
//! in dark the island's ground is the dark palette's panel, the colour
//! Settings' page is drawn on, and not the light one.
//!
//! Left for a page of the app's own, the island hibernates under the open
//! dialog, and the window goes on drawing Settings. The GPUI surface the
//! dialog draws over the page (its close button) sits in the page's view,
//! which hibernation frees, so the window keeps that surface's view alive
//! until it removes it. Freed with the page, the view still got a message,
//! which crashed the app only when its memory had been reused: a build
//! without the kept view can pass this step. Hibernation is shortened to
//! half a second here.
//!
//! The theme, the hibernation delay and Settings are put back after.

#![cfg(target_os = "macos")]

use std::time::Duration;

use anyhow::Result;
use gpui::{App, AsyncApp, Entity};
use lattice_settings::SettingsTab;
use lattice_ui::{ActiveLattice as _, Appearance, LatticeTheme};
use lattice_webview::{Island, IslandState};
use serde_json::json;

use super::{super::Run, Steps};

const GROUND: &str =
    "Settings' AI pages lay the dark panel under their page after a switch from light";
const HIBERNATE: &str = "Settings' AI page, left for another page, hibernates under the open dialog and the window goes on drawing";

/// How long the page stays hidden before it hibernates, in this module.
const HIBERNATE_AFTER: Duration = Duration::from_millis(500);

impl Run {
    pub(super) async fn settings_island(&self, cx: &mut AsyncApp, steps: &mut Steps) -> Result<()> {
        let appearance = cx.update(|cx| LatticeTheme::appearance(cx));
        if let Err(error) = self.settings_island_ground(cx, steps).await {
            steps.check(GROUND, false, json!({ "error": format!("{error:#}") }));
        }
        if let Err(error) = self.settings_island_hibernate(cx, steps).await {
            steps.check(HIBERNATE, false, json!({ "error": format!("{error:#}") }));
        }
        cx.update(|cx| {
            lattice_webview::set_hibernate_after(None, cx);
            LatticeTheme::set_appearance(appearance, cx);
            self.shell.update(cx, |shell, cx| shell.close_settings(cx));
        });
        self.pause(cx, Duration::from_millis(300)).await;
        Ok(())
    }

    /// Settings' Synara island, once it is made.
    fn settings_synara_island(&self, cx: &App) -> Option<Entity<Island>> {
        let dialog = self.shell.read(cx).settings.clone()?;
        dialog.read(cx).synara_island(cx)
    }

    async fn settings_island_ground(&self, cx: &mut AsyncApp, steps: &mut Steps) -> Result<()> {
        let light = cx.update(|cx| {
            LatticeTheme::set_appearance(Appearance::Light, cx);
            cx.palette().panel
        });
        self.with_window(cx, |shell, window, cx| {
            shell.update(cx, |shell, cx| {
                shell.open_settings(Some(SettingsTab::Agent), window, cx)
            })
        })?;
        let made = self
            .wait_for(cx, Duration::from_secs(10), |_, cx| {
                self.settings_synara_island(cx).is_some()
            })
            .await;
        let ground = |cx: &App| {
            self.settings_synara_island(cx)
                .and_then(|island| island.read(cx).ground(cx))
        };
        let in_light = cx.update(|cx| ground(cx));

        let (dark, in_dark) = cx.update(|cx| {
            LatticeTheme::set_appearance(Appearance::Dark, cx);
            (cx.palette().panel, ground(cx))
        });
        steps.check(
            GROUND,
            made && light != dark && in_light == Some(light) && in_dark == Some(dark),
            json!({
                "island_made": made,
                "light_panel": format!("{light:?}"),
                "dark_panel": format!("{dark:?}"),
                "ground_in_light": format!("{in_light:?}"),
                "ground_in_dark": format!("{in_dark:?}"),
            }),
        );
        Ok(())
    }

    async fn settings_island_hibernate(&self, cx: &mut AsyncApp, steps: &mut Steps) -> Result<()> {
        let state = |cx: &App| {
            self.settings_synara_island(cx)
                .map(|island| island.read(cx).state().clone())
        };
        // Drawn and shown, so the dialog's surface over the page is made.
        let shown = self
            .wait_for(cx, Duration::from_secs(20), |_, cx| {
                state(cx) == Some(IslandState::Ready)
                    && self
                        .shell
                        .read(cx)
                        .settings
                        .as_ref()
                        .is_some_and(|dialog| dialog.read(cx).synara_shown(cx))
            })
            .await;
        cx.update(|cx| {
            lattice_webview::set_hibernate_after(Some(HIBERNATE_AFTER), cx);
            if let Some(dialog) = self.shell.read(cx).settings.clone() {
                dialog.update(cx, |dialog, cx| {
                    dialog.open_tab(SettingsTab::Appearance, cx)
                });
            }
        });
        let hibernated = self
            .wait_for(cx, Duration::from_secs(6), |_, cx| {
                state(cx) == Some(IslandState::Hibernated)
            })
            .await;
        // A surface the composition drops stays up to half a second, and
        // frames go on past that.
        self.pause(cx, Duration::from_millis(1500)).await;
        let (open, tab) = cx.update(|cx| {
            let dialog = self.shell.read(cx).settings.clone();
            (dialog.is_some(), dialog.map(|dialog| dialog.read(cx).tab()))
        });
        steps.check(
            HIBERNATE,
            shown && hibernated && open && tab == Some(SettingsTab::Appearance),
            json!({
                "page_shown": shown,
                "hibernated": hibernated,
                "settings_open": open,
                "tab": format!("{tab:?}"),
                "state": format!("{:?}", cx.update(|cx| state(cx))),
            }),
        );
        Ok(())
    }
}

/// This file's registration as the e2e module `settings_island`
/// (`registry.rs`).
pub(super) const MODULE: super::registry::Module = super::registry::Module {
    after: super::registry::After::Terminal,
    rank: 62,
    needs: &[],
    setup: false,
    covers: &[
        "gpui/crates/lattice-webview/src/island.rs",
        "gpui/crates/lattice-webview/src/island/build.rs",
        "gpui/crates/lattice-gpui/src/agent/surface.rs",
        "gpui/patches/gpui-fast/crates/gpui_macos/src/fast/composition.rs",
        "gpui/patches/gpui-fast/crates/gpui_macos/src/fast/composition_retire.rs",
    ],
    run: |run, cx, steps, _| Box::pin(run.settings_island(cx, steps)),
};
