//! Closing the Agent or Source control panel by its tab's ✕ hides its page
//! with it. The page is a native view over the window, so one left active
//! stays drawn over its neighbours until the island's own poll notices
//! (the user's report: the Agent's page lingering after the panel closed).

#![cfg(target_os = "macos")]

use std::time::Duration;

use anyhow::{Context as _, Result};
use gpui::{AsyncApp, point};
use lattice_ui::components::{TAB_CLOSE, TAB_CLOSE_INSET};
use serde_json::json;

use super::{Run, Steps};

impl Run {
    async fn agent_close(&self, cx: &mut AsyncApp, steps: &mut Steps) -> Result<()> {
        let _foreground = self.foreground(cx, "closing the Agent panel").await?;
        for (view, step) in [
            (
                "agent",
                "Agent: its tab's ✕ hides the page as the panel closes, and reopening shows it again",
            ),
            (
                "git",
                "Source control: its tab's ✕ hides the page as the panel closes, and reopening shows it again",
            ),
        ] {
            self.open_agent_side(cx, view)?;
            let surface = cx.update(|cx| {
                let agent = &self.shell.read(cx).agent;
                let panel = if view == "git" {
                    &agent.git
                } else {
                    &agent.panel
                };
                panel.read(cx).surface().clone()
            });
            let Some(island) = cx.update(|cx| surface.read(cx).island().cloned()) else {
                steps.check(
                    step,
                    false,
                    json!({ "reason": "no island: the island pages are not built" }),
                );
                continue;
            };
            let shown = self
                .wait_for(cx, Duration::from_secs(20), |_, cx| {
                    surface.read(cx).is_drawn() && island.read(cx).native_visible(cx)
                })
                .await;
            self.settle_workspace(cx).await?;

            let tab = self
                .with_window(cx, |shell, _, cx| {
                    let shell = shell.read(cx);
                    let (_, panel, _) = shell.placement(view, cx)?;
                    shell
                        .workspace()
                        .read(cx)
                        .tab_bounds(&panel)
                        .into_iter()
                        .find(|(id, _)| id == view)
                        .map(|(_, bounds)| bounds)
                })?
                .with_context(|| format!("{view} has no tab drawn"))?;
            let close = point(
                tab.right() - TAB_CLOSE_INSET - TAB_CLOSE / 2.,
                tab.center().y,
            );
            self.native_click(cx, close).await?;
            let closed = self
                .wait_for(cx, Duration::from_secs(3), |shell, cx| {
                    shell.read(cx).placement(view, cx).is_none()
                })
                .await;
            // Not whether the native view is visible: the poll hides it in
            // the end either way, at a time of its own.
            let active = cx.update(|cx| island.read(cx).is_active());

            self.open_agent_side(cx, view)?;
            let again = self
                .wait_for(cx, Duration::from_secs(20), |_, cx| {
                    island.read(cx).is_active() && island.read(cx).native_visible(cx)
                })
                .await;
            steps.check(
                step,
                shown && closed && !active && again,
                json!({ "shown": shown, "closed": closed, "page_active_after_close": active, "shown_again": again }),
            );
        }
        // Source control is not in the layout the module began with.
        self.with_window(cx, |shell, _, cx| {
            let workspace = shell.read(cx).workspace().clone();
            workspace.update(cx, |workspace, cx| workspace.close(&["git".into()], cx));
        })?;
        Ok(())
    }

    fn open_agent_side(&self, cx: &mut AsyncApp, view: &str) -> Result<()> {
        self.with_window(cx, |shell, window, cx| {
            shell.update(cx, |shell, cx| match view {
                "git" => shell.open_git(None, window, cx),
                _ => shell.show_view(view, true, window, cx),
            })
        })
    }
}

/// This file's registration as the e2e module `agent_close` (`registry.rs`).
pub(super) const MODULE: super::registry::Module = super::registry::Module {
    after: super::registry::After::Repair,
    rank: 90,
    needs: &[],
    setup: false,
    covers: &["gpui/crates/lattice-gpui/src/agent.rs"],
    run: |run, cx, steps, _| Box::pin(run.agent_close(cx, steps)),
};
