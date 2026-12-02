//! Settings' own controls under the pointer, end to end: the Open tabs
//! select opens its list where it is drawn, takes the pointer's choice and
//! leaves Settings open, and the MCP host switch flips where it is drawn,
//! asks first, and takes the host down again.
//!
//! The presses are native ones, through the window (`native::send_click`), so
//! the route AppKit and the window's overlay view take is the one tested:
//! neither control had a pointer check of its own before this one, which is
//! how a report that a press on them closed the sheet went unanswered.

#![cfg(unix)]

use std::time::Duration;

use anyhow::Result;
use gpui::{AsyncApp, Bounds, Pixels, Point, point, px};
use lattice_settings::SettingsTab;
use lattice_ui::components::{MENU_INSET, MENU_OFFSET};
use serde_json::json;

use super::{super::Run, Steps};
use crate::{native, settings};

impl Run {
    /// What the parity probes recorded under `name`, once it has drawn.
    async fn settings_region(
        &self,
        cx: &mut AsyncApp,
        name: &'static str,
    ) -> Option<Bounds<Pixels>> {
        let recorded = |_cx: &mut gpui::App| {
            lattice_ui::parity::regions()
                .get(name)
                .and_then(|region| region.bounds)
        };
        if cx.update(recorded).is_some() {
            return cx.update(recorded);
        }
        self.wait_for(cx, Duration::from_secs(5), move |_, cx| {
            recorded(cx).is_some()
        })
        .await;
        cx.update(recorded)
    }

    /// Settings is open, on any page.
    fn settings_shown(shell: &gpui::Entity<crate::shell::Shell>, cx: &gpui::App) -> bool {
        shell.read(cx).settings.is_some()
    }

    /// A press and release at `at`, through the window as a hand's is.
    async fn native_click(&self, cx: &mut AsyncApp, at: Point<Pixels>) -> Result<()> {
        let native = self.native(cx)?;
        native::send_mouse(native, native::Mouse::Moved, at)?;
        self.pause(cx, Duration::from_millis(150)).await;
        native::send_click(native, at)
    }

    async fn settings_controls(&self, cx: &mut AsyncApp, steps: &mut Steps) -> Result<()> {
        lattice_ui::parity::enable();
        lattice_ui::parity::forget("settings/");
        let before = cx.update(|cx| settings::get(cx).appearance.max_open_tabs);
        self.with_window(cx, |shell, window, cx| {
            shell.update(cx, |shell, cx| {
                shell.open_settings(Some(SettingsTab::Appearance), window, cx)
            })
        })?;
        self.pause(cx, Duration::from_millis(900)).await;

        // Native presses need the window in front (`input_lock.rs`).
        let _front = self.foreground(cx, "Settings' controls").await?;

        // The Open tabs select: a press on it opens the list where the row
        // draws it, and Settings stays as it was.
        let mut row = self.settings_region(cx, "settings/select/open-tabs").await;
        let mut opened = None;
        let mut chosen = None;
        if let Some(select) = row {
            self.native_click(cx, select.center()).await?;
            self.pause(cx, Duration::from_millis(600)).await;
            opened = Some(cx.update(|cx| Self::settings_shown(&self.shell, cx)));
            // The list's second entry ("5 tabs") stands under the trigger:
            // its 4px offset, the surface's own 4px inset, then a 32px row.
            let option = point(
                select.center().x,
                select.bottom() + MENU_OFFSET + MENU_INSET + px(32. + 16.),
            );
            self.native_click(cx, option).await?;
            self.pause(cx, Duration::from_millis(500)).await;
            chosen = Some(cx.update(|cx| settings::get(cx).appearance.max_open_tabs));
        }
        steps.check(
            "a press on Settings' Open tabs select opens its list instead of closing the sheet",
            row.is_some() && opened == Some(true),
            json!({ "select": format!("{row:?}"), "settings_open": opened }),
        );
        steps.check(
            "picking an entry in the Open tabs select sets the cap and leaves the sheet open",
            chosen == Some(5) && opened == Some(true),
            json!({ "max_open_tabs": chosen, "settings_open": opened }),
        );
        cx.update(|cx| {
            settings::update_appearance(cx, |appearance| appearance.max_open_tabs = before)
        });

        // Settings › Agent › MCP host: the switch flips where it is drawn,
        // after its question, and the session's socket follows it.
        let mcp_before = cx.update(|cx| settings::get(cx).mcp_host);
        self.with_window(cx, |shell, window, cx| {
            shell.update(cx, |shell, cx| {
                shell.open_settings(Some(SettingsTab::McpHost), window, cx)
            })
        })?;
        self.pause(cx, Duration::from_millis(900)).await;
        lattice_ui::parity::forget("settings/switch/mcp-host");
        lattice_ui::parity::forget("confirm/");
        row = self.settings_region(cx, "settings/switch/mcp-host").await;
        let mut asked = None;
        let mut on = None;
        if let Some(switch) = row {
            self.native_click(cx, switch.center()).await?;
            self.pause(cx, Duration::from_millis(700)).await;
            asked = Some(cx.update(|cx| Self::settings_shown(&self.shell, cx)));
            if let Some(answer) = self.settings_region(cx, "confirm/answer").await {
                self.native_click(cx, answer.center()).await?;
            }
            self.wait_for(cx, Duration::from_secs(3), |_, cx| {
                settings::get(cx).mcp_host
            })
            .await;
            self.pause(cx, Duration::from_millis(400)).await;
            on = Some(cx.update(|cx| {
                let socket = crate::shell::mcp_host::session(cx).map(|session| session.socket);
                json!({
                    "enabled": settings::get(cx).mcp_host,
                    "socket": socket.map(|socket| socket.display().to_string()),
                })
            }));
        }
        steps.check(
            "a press on Settings' MCP host switch asks first and turns the host on, Settings staying open",
            row.is_some()
                && asked == Some(true)
                && on
                    .as_ref()
                    .is_some_and(|on| on["enabled"] == true && on["socket"].is_string()),
            json!({ "settings_open": asked, "mcp_host": on }),
        );

        // Off again, from the switch, and the socket goes with it. The row
        // draws its "On" caption now, which moves nothing above it.
        lattice_ui::parity::forget("settings/switch/mcp-host");
        row = self.settings_region(cx, "settings/switch/mcp-host").await;
        if let Some(switch) = row {
            self.native_click(cx, switch.center()).await?;
        }
        let off = self
            .wait_for(cx, Duration::from_secs(3), |_, cx| {
                !settings::get(cx).mcp_host
            })
            .await;
        self.pause(cx, Duration::from_millis(400)).await;
        let after = cx.update(|cx| {
            json!({
                "enabled": settings::get(cx).mcp_host,
                "socket": crate::shell::mcp_host::session(cx).is_some(),
                "settings_open": Self::settings_shown(&self.shell, cx),
            })
        });
        steps.check(
            "a press on the switch again turns the MCP host off and closes its socket",
            off && after["enabled"] == false && after["socket"] == false,
            after,
        );
        cx.update(|cx| {
            if settings::get(cx).mcp_host {
                crate::shell::mcp_host::set_enabled(false, cx);
            }
            crate::settings::update(cx, |settings| settings.mcp_host = mcp_before);
        });

        self.with_window(cx, |shell, _, cx| {
            shell.update(cx, |shell, cx| shell.close_settings(cx))
        })?;
        self.pause(cx, Duration::from_millis(300)).await;
        Ok(())
    }
}

/// This file's registration as the e2e module `settings_controls`.
pub(super) const MODULE: super::registry::Module = super::registry::Module {
    after: super::registry::After::Terminal,
    rank: 61,
    needs: &[],
    setup: true,
    covers: &[
        "gpui/crates/lattice-gpui/src/settings/controls.rs",
        "gpui/crates/lattice-gpui/src/settings/mcp_host_pane.rs",
        "gpui/crates/lattice-gpui/src/settings/appearance_pane.rs",
        "gpui/crates/lattice-ui/src/components/select.rs",
        "gpui/crates/lattice-ui/src/components/form.rs",
        "gpui/patches/gpui-base/src/sheet.rs",
    ],
    run: |run, cx, steps, _| Box::pin(run.settings_controls(cx, steps)),
};
