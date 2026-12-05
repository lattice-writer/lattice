//! Settings' group cards keep their hairlines off what sits under them: on
//! every page the GPUI app draws itself, nothing a group holds besides its
//! rows (a key's field, a notice, a list) starts within `MIN_GAP` of a
//! hairline above it. A field that belongs to the row naming it has no
//! hairline over it at all (`controls::joined`), and a block among the rows
//! starts 12px under its hairline (`controls::block`). Leo's report of
//! 2026-12-04: OpenAlex's key field sat on the hairline under its row.
//!
//! The hairlines and the blocks' contents are read from the parity probes
//! `controls.rs` numbers (`settings/hairline/<n>`, `settings/content/<n>`).
//! With `LATTICE_E2E_SHOTS=DIR` the pages that hold such fields are saved in
//! light and dark, English and Chinese, as
//! `settings-dividers-<row>-<theme>-<lang>.png`.

use std::time::Duration;

use anyhow::Result;
use gpui::{AsyncApp, Bounds, Entity, Pixels};
use lattice_settings::{Choice as _, InterfaceLanguage, SettingsTab, ThemePreference};
use serde_json::json;

use super::{super::Run, Steps};
use crate::settings::{self, SettingsDialog};

/// The least room between a hairline and the content under it.
const MIN_GAP: f32 = 8.;

/// The pages the GPUI app draws itself, or a part of; Synara's draw in their
/// island.
const PAGES: &[SettingsTab] = &[
    SettingsTab::Appearance,
    SettingsTab::Editor,
    SettingsTab::ModelEndpoint,
    SettingsTab::AgentDisplay,
    // Synara's connections draw in their island; the MCP host's section
    // under them is the app's own.
    SettingsTab::Mcp,
    SettingsTab::Environment,
    SettingsTab::Literature,
    SettingsTab::Plugins,
    SettingsTab::Doctor,
    SettingsTab::Overleaf,
    SettingsTab::Logs,
    SettingsTab::Acknowledgements,
];

/// The rows with a field under them, scrolled to for the shots; `None` is
/// the page's top.
const SHOTS: &[(SettingsTab, Option<&str>, &str)] = &[
    (
        SettingsTab::Literature,
        Some("literature-openalex"),
        "openalex",
    ),
    (
        SettingsTab::Literature,
        Some("literature-semanticscholar"),
        "semanticscholar",
    ),
    (
        SettingsTab::Literature,
        Some("literature-email"),
        "crossref",
    ),
    (
        SettingsTab::ModelEndpoint,
        Some("model-endpoint-address"),
        "model-endpoint",
    ),
    (
        SettingsTab::ModelEndpoint,
        Some("model-endpoint-models"),
        "model-endpoint-models",
    ),
    (SettingsTab::Mcp, Some("mcp-host"), "mcp-host"),
];

/// Every frame numbers the probes afresh, so one part can be recorded under
/// several numbers: each place counts once.
fn parts(kind: &str) -> Vec<Bounds<Pixels>> {
    let prefix = format!("settings/{kind}/");
    let mut parts = Vec::new();
    for (name, region) in lattice_ui::parity::regions() {
        if let Some(bounds) = region.bounds.filter(|_| name.starts_with(&prefix))
            && !parts.contains(&bounds)
        {
            parts.push(bounds);
        }
    }
    parts
}

impl Run {
    pub(super) async fn settings_dividers(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
    ) -> Result<()> {
        lattice_ui::parity::enable();
        let before = cx.update(|cx| settings::get(cx).clone());
        self.with_window(cx, |shell, window, cx| {
            shell.update(cx, |shell, cx| {
                shell.open_settings(Some(SettingsTab::Literature), window, cx)
            })
        })?;
        let opened = self
            .wait_for(cx, Duration::from_secs(3), |shell, cx| {
                shell.read(cx).settings.is_some()
            })
            .await;
        let dialog = cx.update(|cx| self.shell.read(cx).settings.clone());
        let Some(dialog) = dialog.filter(|_| opened) else {
            steps.check("Settings opens for its dividers", false, json!({}));
            return Ok(());
        };

        let mut pages = Vec::new();
        let mut clear = true;
        let mut literature_blocks = 0;
        let mut spaced = 0;
        for tab in PAGES {
            let (hairlines, contents) = self.measure(cx, &dialog, *tab).await;
            let collisions: Vec<_> = contents
                .iter()
                .filter_map(|content| {
                    let top = f32::from(content.origin.y);
                    hairlines
                        .iter()
                        .filter(|line| {
                            line.left() < content.right() && content.left() < line.right()
                        })
                        .map(|line| top - f32::from(line.origin.y))
                        .find(|gap| (0. ..MIN_GAP).contains(gap))
                        .map(|gap| json!({ "top": top, "gap": gap }))
                })
                .collect();
            spaced += contents
                .iter()
                .filter(|content| {
                    hairlines.iter().any(|line| {
                        let gap = f32::from(content.origin.y) - f32::from(line.origin.y);
                        (MIN_GAP..16.).contains(&gap)
                    })
                })
                .count();
            if *tab == SettingsTab::Literature {
                literature_blocks = contents.len();
            }
            clear &= collisions.is_empty();
            pages.push(json!({
                "tab": tab.tag(),
                "hairlines": hairlines.len(),
                "blocks": contents.len(),
                "collisions": collisions,
            }));
        }
        // Literature holds four groups' fields, and Model endpoint's and MCP
        // host's notes sit 12px under a hairline: a run that measured none
        // of them measured nothing.
        steps.check(
            "no Settings field or notice starts on a group's hairline (8px at least between them)",
            clear && literature_blocks >= 4 && spaced >= 2,
            json!({ "pages": pages, "spaced": spaced }),
        );

        if let Some(dir) = std::env::var_os("LATTICE_E2E_SHOTS") {
            // Switching the language reinstalls the menus, which activates
            // the app.
            let _front = self.foreground(cx, "Settings dividers' shots").await?;
            std::fs::create_dir_all(&dir)?;
            for (theme, theme_name) in [
                (ThemePreference::Light, "light"),
                (ThemePreference::Dark, "dark"),
            ] {
                for (language, language_name) in [
                    (InterfaceLanguage::En, "en"),
                    (InterfaceLanguage::ZhCn, "zh"),
                ] {
                    cx.update(|cx| {
                        settings::update(cx, |s| {
                            s.theme_preference = theme;
                            s.appearance.interface_language = language;
                        })
                    });
                    self.pause(cx, Duration::from_millis(300)).await;
                    for (tab, row, name) in SHOTS {
                        self.show_row(cx, &dialog, *tab, *row).await;
                        let out = std::path::Path::new(&dir)
                            .join(format!(
                                "settings-dividers-{name}-{theme_name}-{language_name}.png"
                            ))
                            .display()
                            .to_string();
                        self.capture(cx, &out).await?;
                    }
                }
            }
        }

        cx.update(|cx| {
            settings::update(cx, |s| {
                s.theme_preference = before.theme_preference;
                s.appearance.interface_language = before.appearance.interface_language;
                s.settings_tab = before.settings_tab;
            })
        });
        self.with_window(cx, |shell, _, cx| {
            shell.update(cx, |shell, cx| shell.close_settings(cx))
        })?;
        self.pause(cx, Duration::from_millis(200)).await;
        Ok(())
    }

    /// Open `tab`, redraw it with the numbered probes forgotten, and read
    /// its hairlines and its blocks' contents.
    async fn measure(
        &self,
        cx: &mut AsyncApp,
        dialog: &Entity<SettingsDialog>,
        tab: SettingsTab,
    ) -> (Vec<Bounds<Pixels>>, Vec<Bounds<Pixels>>) {
        cx.update(|cx| dialog.update(cx, |dialog, cx| dialog.open_tab(tab, cx)));
        // Literature reads the keychain the first time it is drawn.
        self.pause(cx, Duration::from_millis(600)).await;
        lattice_ui::parity::forget("settings/hairline/");
        lattice_ui::parity::forget("settings/content/");
        cx.update(|cx| dialog.update(cx, |_, cx| cx.notify()));
        self.pause(cx, Duration::from_millis(250)).await;
        let measured = (parts("hairline"), parts("content"));
        lattice_ui::parity::forget("settings/hairline/");
        lattice_ui::parity::forget("settings/content/");
        measured
    }

    /// Open `tab` scrolled to `row`, as Settings search reveals it, and
    /// wait out the reveal's wash.
    async fn show_row(
        &self,
        cx: &mut AsyncApp,
        dialog: &Entity<SettingsDialog>,
        tab: SettingsTab,
        row: Option<&str>,
    ) {
        let entry = cx.update(|cx| {
            let has_project = dialog.read(cx).has_project();
            settings::search::entries(has_project, None)
                .into_iter()
                .find(|entry| entry.tab == tab && entry.id == row)
        });
        cx.update(|cx| {
            dialog.update(cx, |dialog, cx| match entry {
                Some(entry) if row.is_some() => dialog.open_entry(entry, cx),
                _ => dialog.open_tab(tab, cx),
            })
        });
        self.pause(cx, Duration::from_millis(1800)).await;
    }
}

/// This file's registration as the e2e module `settings_dividers`
/// (`registry.rs`).
pub(super) const MODULE: super::registry::Module = super::registry::Module {
    after: super::registry::After::Terminal,
    rank: 62,
    needs: &[],
    setup: true,
    covers: &["gpui/crates/lattice-gpui/src/settings"],
    run: |run, cx, steps, _| Box::pin(run.settings_dividers(cx, steps)),
};
