#![cfg(target_os = "macos")]
//! A live switch of the interface language (LATA-159), end to end: what was
//! drawn in one language reads the other on its next draw, with no restart,
//! in both directions:
//!
//! - the PDF's find field, made with the PDF panel before the switch;
//! - Settings' search box, open while the switch is made there;
//! - the Git workspace's Changes and Pull requests tabs, the Agent island's
//!   page, first loaded in Chinese (as on a Chinese system) and shown again
//!   after each switch: once after its hidden page hibernated, once while it
//!   was kept.
//!
//! With `LATTICE_E2E_SHOTS` it saves the window before and after each
//! switch (`live-language-<surface>-<language>`).

use std::{path::Path, time::Duration};

use anyhow::Result;
use gpui::{AsyncApp, Entity};
use lattice_i18n::{t, tc};
use lattice_settings::{InterfaceLanguage, SettingsTab};
use lattice_webview::IslandState;
use serde_json::{Value, json};

use super::Steps;
use crate::{scenario::Run, settings};

/// How long the island's page has to answer a switch.
const ISLAND: Duration = Duration::from_secs(10);

const GIT_TABS: &str = "(() => { const header = document.querySelector('.agent-git-workspace-header'); \
     return JSON.stringify(header ? [...header.querySelectorAll('[role=tab]')].map((tab) => tab.textContent.trim()) : []); })()";

const GIT_CLOSE: &str =
    "(() => { document.querySelector('.agent-git-workspace-close').click(); return 'true'; })()";

impl Run {
    async fn live_language(&self, cx: &mut AsyncApp, steps: &mut Steps) -> Result<()> {
        cx.update(|cx| lattice_webview::set_hibernate_after(Some(Duration::from_millis(1500)), cx));
        let result = self.live_language_steps(cx, steps).await;
        cx.update(|cx| {
            lattice_webview::set_hibernate_after(None, cx);
            self.shell.update(cx, |shell, cx| shell.close_settings(cx));
            settings::update_appearance(cx, |a| a.interface_language = InterfaceLanguage::En);
        });
        self.frame_after_input(cx).await?;
        result
    }

    async fn live_language_steps(&self, cx: &mut AsyncApp, steps: &mut Steps) -> Result<()> {
        cx.update(|cx| {
            settings::update_appearance(cx, |a| a.interface_language = InterfaceLanguage::ZhCn)
        });
        self.with_window(cx, |shell, window, cx| {
            shell.update(cx, |shell, cx| shell.show_view("pdf", false, window, cx))
        })?;
        self.frame_after_input(cx).await?;

        // The Git workspace, its page loaded in Chinese and put away again.
        self.with_window(cx, |shell, window, cx| {
            shell.update(cx, |shell, cx| shell.open_git(None, window, cx))
        })?;
        let git = cx.update(|cx| self.shell.read(cx).agent.git.read(cx).surface().clone());
        let island = cx.update(|cx| git.read(cx).island().cloned());
        let drawn = self
            .wait_for(cx, Duration::from_secs(20), |_, cx| git.read(cx).is_drawn())
            .await;
        let chinese = [tc!("git panel", "Changes"), t!("Pull requests")].map(str::to_string);
        let tabs = match &island {
            Some(island) => self.git_tabs_become(cx, island, &chinese).await,
            None => Value::Null,
        };
        steps.check(
            "the Git workspace's tabs read Chinese before the switch",
            drawn && tabs == json!(chinese),
            json!({ "drawn": drawn, "tabs": tabs }),
        );
        self.live_language_shot(cx, "git-before").await;
        self.close_git(cx, island.as_ref()).await;

        for (language, look, hibernate) in [
            (InterfaceLanguage::En, "en", true),
            (InterfaceLanguage::ZhCn, "zh", false),
        ] {
            // The hidden page torn down now, as the hidden period would
            // (unless the page holds itself, which the check's detail says).
            let hibernated = hibernate
                && cx.update(|cx| {
                    island.as_ref().is_some_and(|island| {
                        island.update(cx, |island, cx| island.hibernate(cx));
                        matches!(island.read(cx).state(), IslandState::Hibernated)
                    })
                });
            // Settings open, and the switch made on its Appearance page.
            self.with_window(cx, |shell, window, cx| {
                shell.update(cx, |shell, cx| {
                    shell.open_settings(Some(SettingsTab::Appearance), window, cx)
                })
            })?;
            let opened = self
                .wait_for(cx, Duration::from_secs(3), |shell, cx| {
                    shell.read(cx).settings.is_some()
                })
                .await;
            let dialog = cx.update(|cx| self.shell.read(cx).settings.clone());
            self.frame_after_input(cx).await?;
            cx.update(|cx| settings::update_appearance(cx, |a| a.interface_language = language));
            self.frame_after_input(cx).await?;
            self.pause(cx, Duration::from_millis(300)).await;

            let search = cx.update(|cx| {
                dialog
                    .as_ref()
                    .map(|dialog| dialog.read(cx).search_placeholder(cx))
            });
            let wanted = t!("Search");
            steps.check(
                &format!("Settings' search box reads {look} on the draw after the switch"),
                opened && search.as_deref() == Some(wanted),
                json!({ "placeholder": search, "wanted": wanted }),
            );
            self.live_language_shot(cx, &format!("settings-{look}"))
                .await;
            cx.update(|cx| self.shell.update(cx, |shell, cx| shell.close_settings(cx)));
            self.frame_after_input(cx).await?;

            let find = cx.update(|cx| {
                let view = self.shell.read(cx).pdf().read(cx).live_view().clone();
                view.read(cx).find_placeholder(cx)
            });
            let wanted = t!("Find in PDF");
            steps.check(
                &format!("the PDF's find field reads {look} after the switch"),
                find.as_ref() == wanted,
                json!({ "placeholder": find, "wanted": wanted }),
            );

            // The Git workspace shown again: its page built again from
            // hibernation, or the one kept from before the switch.
            self.with_window(cx, |shell, window, cx| {
                shell.update(cx, |shell, cx| shell.open_git(None, window, cx))
            })?;
            let wanted = [tc!("git panel", "Changes"), t!("Pull requests")].map(str::to_string);
            let tabs = match &island {
                Some(island) => self.git_tabs_become(cx, island, &wanted).await,
                None => Value::Null,
            };
            steps.check(
                &format!("the Git workspace's tabs read {look} after the switch"),
                tabs == json!(wanted),
                json!({ "tabs": tabs, "wanted": wanted, "hibernated": hibernated }),
            );
            self.live_language_shot(cx, &format!("git-{look}")).await;
            self.close_git(cx, island.as_ref()).await;
        }
        Ok(())
    }

    /// The Git workspace's tab labels once they read `wanted`, or as they
    /// still read when the island's time is up.
    async fn git_tabs_become(
        &self,
        cx: &mut AsyncApp,
        island: &Entity<lattice_webview::Island>,
        wanted: &[String],
    ) -> Value {
        let started = std::time::Instant::now();
        loop {
            let tabs = self.evaluate(cx, island, GIT_TABS).await;
            if tabs == json!(wanted) || started.elapsed() > ISLAND {
                return tabs;
            }
            self.pause(cx, Duration::from_millis(200)).await;
        }
    }

    /// Put the Git workspace away with its own close button.
    async fn close_git(&self, cx: &mut AsyncApp, island: Option<&Entity<lattice_webview::Island>>) {
        if let Some(island) = island {
            self.evaluate(cx, island, GIT_CLOSE).await;
        }
        self.wait_for(cx, Duration::from_secs(3), |shell, cx| {
            !shell.read(cx).view_on_screen("git", cx)
        })
        .await;
    }

    /// Save the window as `live-language-<name>` under `LATTICE_E2E_SHOTS`.
    async fn live_language_shot(&self, cx: &mut AsyncApp, name: &str) {
        if let Some(dir) = std::env::var_os("LATTICE_E2E_SHOTS") {
            let path = Path::new(&dir).join(format!("live-language-{name}.png"));
            if let Err(error) = self.capture(cx, &path.to_string_lossy()).await {
                log::warn!("could not save {}: {error:#}", path.display());
            }
        }
    }
}

/// This file's registration as the e2e module `live_language` (`registry.rs`).
pub(super) const MODULE: super::registry::Module = super::registry::Module {
    after: super::registry::After::Repair,
    rank: 95,
    needs: &[],
    setup: false,
    covers: &[
        "gpui/crates/lattice-gpui/src/settings/localized.rs",
        "gpui/crates/lattice-gpui/src/settings/dialog.rs",
        "gpui/crates/lattice-gpui/src/pdf/view/search.rs",
        "gpui/crates/lattice-gpui/src/agent/surface.rs",
        "gpui/islands/shared/locale.ts",
    ],
    run: |run, cx, steps, _| Box::pin(run.live_language(cx, steps)),
};
