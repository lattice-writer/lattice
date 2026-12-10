//! Settings' AI pages lay the theme's ground under Synara's page, whatever
//! the theme was when the page was first opened. The island behind those
//! pages lives as long as Settings, and once kept the colour of the theme it
//! was made in: opened in light, switched to dark, the page area showed a
//! white pane for as long as the page loaded (about 240 ms) and for a frame
//! after it was left.
//!
//! In light, Settings opens on 模型 (the island is made, or was by an earlier
//! module); in dark the island's ground is the dark palette's panel, the
//! colour Settings' page is drawn on, and not the light one. The theme and
//! Settings are put back after.

#![cfg(target_os = "macos")]

use std::time::Duration;

use anyhow::Result;
use gpui::AsyncApp;
use lattice_settings::SettingsTab;
use lattice_ui::{ActiveLattice as _, Appearance, LatticeTheme};
use serde_json::json;

use super::{super::Run, Steps};

const NAME: &str =
    "Settings' AI pages lay the dark panel under their page after a switch from light";

impl Run {
    pub(super) async fn settings_island_ground(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
    ) -> Result<()> {
        let appearance = cx.update(|cx| LatticeTheme::appearance(cx));
        let result = self.settings_island_ground_steps(cx, steps).await;
        if let Err(error) = &result {
            steps.check(NAME, false, json!({ "error": format!("{error:#}") }));
        }
        cx.update(|cx| {
            LatticeTheme::set_appearance(appearance, cx);
            self.shell.update(cx, |shell, cx| shell.close_settings(cx));
        });
        self.pause(cx, Duration::from_millis(300)).await;
        Ok(())
    }

    async fn settings_island_ground_steps(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
    ) -> Result<()> {
        let light = cx.update(|cx| {
            LatticeTheme::set_appearance(Appearance::Light, cx);
            cx.palette().panel
        });
        self.with_window(cx, |shell, window, cx| {
            shell.update(cx, |shell, cx| {
                shell.open_settings(Some(SettingsTab::Agent), window, cx)
            })
        })?;
        let island = |cx: &mut gpui::App| {
            let dialog = self.shell.read(cx).settings.clone()?;
            dialog.read(cx).synara_island(cx)
        };
        let made = self
            .wait_for(cx, Duration::from_secs(10), |_, cx| island(cx).is_some())
            .await;
        let in_light = cx.update(|cx| island(cx).and_then(|island| island.read(cx).ground(cx)));

        let (dark, in_dark) = cx.update(|cx| {
            LatticeTheme::set_appearance(Appearance::Dark, cx);
            let ground = island(cx).and_then(|island| island.read(cx).ground(cx));
            (cx.palette().panel, ground)
        });
        steps.check(
            NAME,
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
}

/// This file's registration as the e2e module `settings_island_ground`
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
    ],
    run: |run, cx, steps, _| Box::pin(run.settings_island_ground(cx, steps)),
};
