//! Settings › Appearance › Visual editor › Font's list under the pointer
//! (lattice#1489): a press on an entry in the select's list leaves Settings
//! open and chooses that face alone.
//!
//! The list hangs over the Theme group, and the press lands on the part of
//! the entry that lies over the Dark tile, as the report's did: it reaches
//! the entry alone, so the theme stays as it was. Before the list stood
//! above what it covers, the same press also chose Dark, and over Settings'
//! scrim it closed Settings.
//!
//! The presses are native ones, through the window, so the route the
//! platform's events take is the one tested; the report came from Windows.

use std::time::Duration;

use anyhow::Result;
use gpui::{AsyncApp, Bounds, Pixels, Point, point, px};
use lattice_settings::SettingsTab;
use lattice_ui::components::{MENU_INSET, MENU_OFFSET};
use serde_json::json;

use super::super::Steps;
use crate::scenario::Run;
use crate::{native, settings};

const SELECT: &str = "settings/select/prose-font";
/// The Theme group's Dark tile (`theme_art::tile`).
const DARK_TILE: &str = "settings/tile/theme-mode-dark";

impl Run {
    /// What the parity probes recorded under `name`, waiting up to `wait`.
    async fn font_list_region(
        &self,
        cx: &mut AsyncApp,
        name: &'static str,
        wait: Duration,
    ) -> Option<Bounds<Pixels>> {
        let recorded = move |_: &mut gpui::App| {
            lattice_ui::parity::regions()
                .get(name)
                .and_then(|region| region.bounds)
        };
        self.wait_for(cx, wait, move |_, cx| recorded(cx).is_some())
            .await;
        cx.update(recorded)
    }

    /// A press and release at `at`, through the window as a hand's is.
    async fn font_list_click(&self, cx: &mut AsyncApp, at: Point<Pixels>) -> Result<()> {
        let native = self.native(cx)?;
        native::send_mouse(native, native::Mouse::Moved, at)?;
        self.flushed(cx).await;
        native::send_click(native, at)
    }

    pub(super) async fn settings_font_list(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
    ) -> Result<()> {
        let was = cx.update(|cx| settings::get(cx).appearance.clone());
        let theme = cx.update(|cx| settings::get(cx).theme_preference);
        let result = self.settings_font_list_steps(cx, steps).await;
        cx.update(|cx| {
            settings::update_appearance(cx, |appearance| *appearance = was.clone());
            settings::update(cx, |settings| settings.theme_preference = theme);
            self.shell.update(cx, |shell, cx| shell.close_settings(cx));
        });
        self.flushed(cx).await;
        if let Err(error) = result {
            steps.check(
                "a press on Settings' font list keeps Settings open",
                false,
                json!({ "error": format!("{error:#}") }),
            );
        }
        Ok(())
    }

    async fn settings_font_list_steps(&self, cx: &mut AsyncApp, steps: &mut Steps) -> Result<()> {
        // A named face, so an installed one is a change.
        cx.update(|cx| {
            settings::update_appearance(cx, |appearance| appearance.prose_font = "Georgia".into())
        });
        lattice_ui::parity::enable();
        lattice_ui::parity::forget("settings/");
        self.with_window(cx, |shell, window, cx| {
            shell.update(cx, |shell, cx| {
                shell.open_settings(Some(SettingsTab::Appearance), window, cx)
            })
        })?;
        self.flushed(cx).await;
        // The row brought into view, as a search result is.
        let dialog = cx.update(|cx| self.shell.read(cx).settings.clone());
        if let Some(dialog) = &dialog {
            cx.update(|cx| {
                let entry = settings::search::entries(dialog.read(cx).has_project(), None)
                    .into_iter()
                    .find(|entry| {
                        entry.tab == SettingsTab::Appearance && entry.id == Some("prose-font")
                    });
                if let Some(entry) = entry {
                    dialog.update(cx, |dialog, cx| dialog.open_entry(entry, cx));
                }
            });
        }
        self.flushed(cx).await;

        // Native presses need the window in front (`input_lock.rs`).
        let _front = self.foreground(cx, "Settings' font list").await?;
        lattice_ui::parity::forget(SELECT);
        let select = self
            .font_list_region(cx, SELECT, Duration::from_secs(5))
            .await;
        let theme = cx.update(|cx| settings::get(cx).theme_preference);
        let mut listed = None;
        let mut option = None;
        let mut over_dark = None;
        if let Some(select) = select {
            self.font_list_click(cx, select.center()).await?;
            self.flushed(cx).await;
            listed = Some(cx.update(|cx| self.shell.read(cx).settings.is_some()));
            self.snapshot(cx, "settings-font-list-list").await;
            // The eighth entry, the first installed face after Default and
            // the six named ones (`PROSE_FACES`): the list's 4px offset,
            // the surface's own 4px inset, the compact search field and its
            // 4px, then 32px rows, as wide as the trigger at least.
            let top =
                select.bottom() + MENU_OFFSET + MENU_INSET + px(28.) + MENU_INSET + px(32. * 7.);
            let entry = Bounds::from_corners(
                point(select.left() + MENU_INSET, top),
                point(select.right() - MENU_INSET, top + px(32.)),
            );
            let dark = self
                .font_list_region(cx, DARK_TILE, Duration::from_secs(1))
                .await;
            over_dark = dark
                .map(|dark| dark.intersect(&entry))
                .filter(|over| over.size.width > px(4.) && over.size.height > px(4.));
            let at = over_dark.map_or(entry.center(), |over| over.center());
            option = Some(at);
            self.font_list_click(cx, at).await?;
            self.flushed(cx).await;
        }
        let open = cx.update(|cx| self.shell.read(cx).settings.is_some());
        let face = cx.update(|cx| settings::get(cx).appearance.prose_font.clone());
        let theme_after = cx.update(|cx| settings::get(cx).theme_preference);
        self.snapshot(cx, "settings-font-list-chosen").await;
        steps.check(
            "a press on an entry of Settings' font list over the Dark tile keeps Settings open and chooses that face, the theme as it was",
            select.is_some()
                && listed == Some(true)
                && over_dark.is_some()
                && open
                && !face.is_empty()
                && face != "Georgia"
                && theme_after == theme,
            json!({
                "select": format!("{select:?}"),
                "option": format!("{option:?}"),
                "over_dark_tile": format!("{over_dark:?}"),
                "open_with_list": listed,
                "settings_open": open,
                "prose_font": face,
                "theme_before": format!("{theme:?}"),
                "theme_after": format!("{theme_after:?}"),
            }),
        );
        Ok(())
    }
}
