//! Settings › Appearance › Visual editor › Font's "Other font…" under the
//! pointer (lattice#1489): a press on the entry in the select's list leaves
//! Settings open and shows the Font name row under the select, its field
//! ready for a face's name, the face set until then kept.
//!
//! The presses are native ones, through the window, so the route the
//! platform's events take is the one tested; the report came from Windows,
//! where a press on the entry closed Settings.

use std::time::Duration;

use anyhow::Result;
use gpui::{AsyncApp, Bounds, Pixels, Point, point, px};
use lattice_settings::SettingsTab;
use lattice_ui::components::{MENU_INSET, MENU_OFFSET};
use serde_json::json;

use super::{Run, Steps};
use crate::{native, settings};

const SELECT: &str = "settings/select/prose-font";
const NAME_ROW: &str = "settings/row/prose-font-name";

impl Run {
    /// What the parity probes recorded under `name`, waiting up to `wait`.
    async fn other_font_region(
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
    async fn other_font_click(&self, cx: &mut AsyncApp, at: Point<Pixels>) -> Result<()> {
        let native = self.native(cx)?;
        native::send_mouse(native, native::Mouse::Moved, at)?;
        self.pause(cx, Duration::from_millis(150)).await;
        native::send_click(native, at)
    }

    pub(super) async fn settings_other_font(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
    ) -> Result<()> {
        let was = cx.update(|cx| settings::get(cx).appearance.clone());
        let result = self.settings_other_font_steps(cx, steps).await;
        cx.update(|cx| {
            settings::update_appearance(cx, |appearance| *appearance = was.clone());
            self.shell.update(cx, |shell, cx| shell.close_settings(cx));
        });
        self.pause(cx, Duration::from_millis(300)).await;
        if let Err(error) = result {
            steps.check(
                "a press on Settings' Other font… keeps Settings open",
                false,
                json!({ "error": format!("{error:#}") }),
            );
        }
        Ok(())
    }

    async fn settings_other_font_steps(&self, cx: &mut AsyncApp, steps: &mut Steps) -> Result<()> {
        // A listed face, so the select starts away from "Other font…".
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
        self.pause(cx, Duration::from_millis(600)).await;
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
        self.pause(cx, Duration::from_millis(1800)).await;

        // Native presses need the window in front (`input_lock.rs`).
        let _front = self.foreground(cx, "Settings' Other font…").await?;
        lattice_ui::parity::forget(SELECT);
        let select = self
            .other_font_region(cx, SELECT, Duration::from_secs(5))
            .await;
        let mut listed = None;
        let mut option = None;
        if let Some(select) = select {
            self.other_font_click(cx, select.center()).await?;
            self.pause(cx, Duration::from_millis(600)).await;
            listed = Some(cx.update(|cx| self.shell.read(cx).settings.is_some()));
            self.snapshot(cx, "settings-other-font-list").await;
            // "Other font…" is the list's last entry, after Default and the
            // six faces (`PROSE_FACES`): the list's 4px offset, the
            // surface's own 4px inset, then 32px rows.
            let at = point(
                select.center().x,
                select.bottom() + MENU_OFFSET + MENU_INSET + px(32. * 7. + 16.),
            );
            option = Some(at);
            self.other_font_click(cx, at).await?;
            self.pause(cx, Duration::from_millis(800)).await;
        }
        let open = cx.update(|cx| self.shell.read(cx).settings.is_some());
        let name_row = if open {
            self.other_font_region(cx, NAME_ROW, Duration::from_secs(2))
                .await
        } else {
            None
        };
        let face = cx.update(|cx| settings::get(cx).appearance.prose_font.clone());
        self.snapshot(cx, "settings-other-font-chosen").await;
        steps.check(
            "a press on Settings' Other font… keeps Settings open and shows the Font name row, the face kept until a name is typed",
            select.is_some()
                && listed == Some(true)
                && open
                && name_row.is_some()
                && face == "Georgia",
            json!({
                "select": format!("{select:?}"),
                "option": format!("{option:?}"),
                "open_with_list": listed,
                "settings_open": open,
                "name_row": format!("{name_row:?}"),
                "prose_font": face,
            }),
        );
        Ok(())
    }
}

/// This file's registration as the e2e module `settings_other_font`
/// (`registry.rs`).
pub(super) const MODULE: super::registry::Module = super::registry::Module {
    after: super::registry::After::Terminal,
    rank: 96,
    needs: &[],
    setup: false,
    covers: &[
        "gpui/crates/lattice-gpui/src/settings/appearance_pane.rs",
        "gpui/crates/lattice-ui/src/components/select.rs",
    ],
    run: |run, cx, steps, _| Box::pin(run.settings_other_font(cx, steps)),
};
