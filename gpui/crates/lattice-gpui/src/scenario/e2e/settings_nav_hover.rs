//! Settings' left column lights every section under the pointer with its one
//! fluid hover, the last ones included. Leo's report of 2026-12-05: the
//! sections under the first screenful (Diagnostics' and About's) showed no
//! hover, because the fill was laid over the scrolling column's viewport
//! and scrolled away with the content, so it neither heard the pointer over
//! them nor drew there.
//!
//! The pointer moves are native ones, through the window. With
//! `LATTICE_E2E_SHOTS=DIR` an ordinary section and each bottom one are saved
//! hovered, in light and dark, English and Chinese, as
//! `settings-nav-hover-<tab>-<theme>-<lang>.png`.

#![cfg(unix)]

use std::time::Duration;

use anyhow::Result;
use gpui::{AsyncApp, Bounds, Entity, Pixels, Point};
use lattice_settings::{Choice as _, InterfaceLanguage, SettingsTab, ThemePreference};
use serde_json::json;

use super::{super::Run, Steps};
use crate::{
    native,
    settings::{self, SettingsDialog},
};

/// The section the pointer starts on: one in the first screenful.
const ORDINARY: SettingsTab = SettingsTab::Editor;

/// The sections at the column's foot.
const BOTTOM: &[SettingsTab] = &[
    SettingsTab::Doctor,
    SettingsTab::Logs,
    SettingsTab::Acknowledgements,
];

const SETTLE: Duration = Duration::from_millis(250);

fn near(fill: Option<Bounds<Pixels>>, row: Bounds<Pixels>) -> bool {
    fill.is_some_and(|fill| {
        (f32::from(fill.origin.x) - f32::from(row.origin.x)).abs() < 1.
            && (f32::from(fill.origin.y) - f32::from(row.origin.y)).abs() < 1.
            && (f32::from(fill.size.height) - f32::from(row.size.height)).abs() < 1.
    })
}

impl Run {
    pub(super) async fn settings_nav_hover(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
    ) -> Result<()> {
        lattice_ui::parity::enable();
        let before = cx.update(|cx| settings::get(cx).clone());
        let result = self.settings_nav_hover_steps(cx, steps).await;
        cx.update(|cx| {
            settings::update(cx, |s| {
                s.theme_preference = before.theme_preference;
                s.appearance.interface_language = before.appearance.interface_language;
                s.settings_tab = before.settings_tab;
            });
            self.shell.update(cx, |shell, cx| shell.close_settings(cx));
        });
        self.pause(cx, Duration::from_millis(300)).await;
        result
    }

    async fn settings_nav_hover_steps(&self, cx: &mut AsyncApp, steps: &mut Steps) -> Result<()> {
        self.with_window(cx, |shell, window, cx| {
            shell.update(cx, |shell, cx| {
                shell.open_settings(Some(SettingsTab::Appearance), window, cx)
            })
        })?;
        let drawn = self
            .wait_for(cx, Duration::from_secs(3), |shell, cx| {
                shell
                    .read(cx)
                    .settings
                    .as_ref()
                    .and_then(|dialog| dialog.read(cx).nav_hover_snapshot(cx))
                    .is_some_and(|snapshot| !snapshot.rows.is_empty())
            })
            .await;
        let dialog = cx.update(|cx| self.shell.read(cx).settings.clone());
        let Some(dialog) = dialog.filter(|_| drawn) else {
            steps.check(
                "Settings opens with its sections registered with the fluid hover",
                false,
                json!({}),
            );
            return Ok(());
        };
        let tabs = cx.update(|cx| dialog.read(cx).nav_tabs());
        // The column's probe scrolls with its content, so its place is read
        // once, before anything scrolls: the part of the window it shows.
        let column = cx.update(|_| {
            lattice_ui::parity::regions()
                .get("settings/nav")
                .and_then(|region| region.bounds)
        });
        let Some(column) = column else {
            steps.check("Settings' left column is drawn", false, json!({}));
            return Ok(());
        };
        let nav = Nav {
            dialog: &dialog,
            tabs: &tabs,
            column,
        };
        let _front = self.focused(cx, "settings_nav_hover").await?;
        self.pause(cx, SETTLE).await;

        let ordinary = self.hover_section(cx, &nav, ORDINARY).await?;
        steps.check(
            "the pointer over an ordinary Settings section lights it with the column's fill",
            ordinary.lit,
            ordinary.detail.clone(),
        );

        // The bottom sections start below the column's foot: the check
        // covers rows the first screenful does not show.
        let index = tabs
            .iter()
            .position(|tab| *tab == SettingsTab::Acknowledgements);
        let last = cx.update(|cx| {
            dialog
                .read(cx)
                .nav_hover_snapshot(cx)
                .unwrap_or_default()
                .rows
                .iter()
                .find(|(ix, _, _)| Some(*ix) == index)
                .map(|(_, bounds, _)| *bounds)
        });
        steps.check(
            "Acknowledgements starts below the first screenful of Settings' left column",
            last.is_some_and(|last| last.top() >= column.bottom()),
            json!({ "row": format!("{last:?}"), "column": format!("{column:?}") }),
        );

        let mut bottom = Vec::new();
        let mut all_lit = true;
        for tab in BOTTOM {
            let hovered = self.hover_section(cx, &nav, *tab).await?;
            all_lit &= hovered.lit && hovered.visible;
            bottom.push(hovered.detail);
        }
        steps.check(
            "the sections at the column's foot (TeX doctor, Logs, Acknowledgements) light under \
             the pointer as the others do",
            all_lit,
            json!({ "sections": bottom }),
        );

        // The chosen section keeps its accent wash, the bottom one as any.
        cx.update(|cx| {
            dialog.update(cx, |dialog, cx| {
                dialog.open_tab(SettingsTab::Acknowledgements, cx)
            })
        });
        self.pause(cx, SETTLE).await;
        let chosen = self
            .hover_section(cx, &nav, SettingsTab::Acknowledgements)
            .await?;
        let skipped = cx.update(|cx| {
            dialog
                .read(cx)
                .nav_hover_snapshot(cx)
                .unwrap_or_default()
                .rows
                .iter()
                .any(|(ix, _, target)| Some(*ix) == index && !target)
        });
        steps.check(
            "the chosen bottom section keeps its own wash and the fill clears over it",
            skipped && !chosen.lit && chosen.visible,
            chosen.detail,
        );
        cx.update(|cx| {
            dialog.update(cx, |dialog, cx| {
                dialog.open_tab(SettingsTab::Appearance, cx)
            })
        });

        if let Some(dir) = std::env::var_os("LATTICE_E2E_SHOTS") {
            // Switching the language reinstalls the menus, which activates
            // the app.
            let _front = self
                .foreground(cx, "Settings sections' hover shots")
                .await?;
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
                    for tab in std::iter::once(&ORDINARY).chain(BOTTOM) {
                        self.hover_section(cx, &nav, *tab).await?;
                        let out = std::path::Path::new(&dir)
                            .join(format!(
                                "settings-nav-hover-{}-{theme_name}-{language_name}.png",
                                tab.tag()
                            ))
                            .display()
                            .to_string();
                        self.capture(cx, &out).await?;
                    }
                }
            }
        }
        Ok(())
    }

    /// Scroll the column until `tab`'s section is in view, move the pointer
    /// onto it, and read the fill.
    async fn hover_section(
        &self,
        cx: &mut AsyncApp,
        nav: &Nav<'_>,
        tab: SettingsTab,
    ) -> Result<Hovered> {
        let Nav {
            dialog,
            tabs,
            column,
        } = *nav;
        let native = self.native(cx)?;
        let index = tabs.iter().position(|each| *each == tab);
        let snapshot = |cx: &mut AsyncApp| {
            cx.update(|cx| dialog.read(cx).nav_hover_snapshot(cx).unwrap_or_default())
        };
        let row = |cx: &mut AsyncApp| {
            snapshot(cx)
                .rows
                .iter()
                .find(|(ix, _, _)| Some(*ix) == index)
                .map(|(_, bounds, _)| *bounds)
        };
        let Some(mut bounds) = row(cx) else {
            return Ok(Hovered {
                lit: false,
                visible: false,
                detail: json!({ "tab": tab.tag(), "drawn": false }),
            });
        };
        // The column scrolls; bring the row inside it, by the wheel as a hand
        // would, so the fill hears the scroll too.
        for _ in 0..8 {
            let wheel = if bounds.bottom() > column.bottom() {
                -240
            } else if bounds.top() < column.top() {
                240
            } else {
                break;
            };
            native::send_wheel(native, column.center(), wheel)?;
            self.pause(cx, SETTLE).await;
            bounds = row(cx).unwrap_or(bounds);
        }
        let visible = bounds.top() >= column.top() && bounds.bottom() <= column.bottom();
        // In from the column's edge, so each section is a fresh hover.
        let edge: Point<Pixels> = gpui::point(column.right() + gpui::px(40.), bounds.center().y);
        native::send_mouse(native, native::Mouse::Moved, edge)?;
        self.pause(cx, SETTLE).await;
        native::send_mouse(native, native::Mouse::Moved, bounds.center())?;
        self.pause(cx, SETTLE).await;
        let shown = snapshot(cx);
        let lit = shown.lit == index && near(shown.fill, bounds);
        Ok(Hovered {
            lit,
            visible,
            detail: json!({
                "tab": tab.tag(),
                "row": format!("{bounds:?}"),
                "column": format!("{column:?}"),
                "lit": shown.lit,
                "index": index,
                "fill": format!("{:?}", shown.fill),
            }),
        })
    }
}

#[derive(Clone, Copy)]
struct Nav<'a> {
    dialog: &'a Entity<SettingsDialog>,
    tabs: &'a [SettingsTab],
    column: Bounds<Pixels>,
}

struct Hovered {
    lit: bool,
    visible: bool,
    detail: serde_json::Value,
}

/// This file's registration as the e2e module `settings_nav_hover`
/// (`registry.rs`).
pub(super) const MODULE: super::registry::Module = super::registry::Module {
    after: super::registry::After::Terminal,
    rank: 63,
    needs: &[],
    setup: true,
    covers: &[
        "gpui/crates/lattice-gpui/src/settings/nav.rs",
        "gpui/crates/lattice-ui/src/fluid_hover.rs",
    ],
    run: |run, cx, steps, _| Box::pin(run.settings_nav_hover(cx, steps)),
};
