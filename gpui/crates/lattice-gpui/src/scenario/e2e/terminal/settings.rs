//! Settings › Terminal, end to end: each choice redraws the open terminal
//! (colours, face, size, line height, ligatures, cursor), a shell chosen
//! there starts new terminals only, and the choices are in `settings.json`
//! for the next launch. With `LATTICE_TERMINAL_SHOTS=DIR` it saves the
//! window under a built-in scheme in each appearance.

use std::time::Duration;

use anyhow::Result;
use gpui::AsyncApp;
use lattice_settings::{SettingsTab, TerminalCursor, TerminalMode, TerminalScheme};
use serde_json::json;

use super::{super::super::Run, super::Steps};
use crate::terminal::{NewTerminal, ToggleTerminalPanel};

impl Run {
    /// In one foreground section: the new terminal's focus and Settings
    /// opening both activate the app.
    pub(in crate::scenario::e2e) async fn terminal_settings(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
    ) -> Result<()> {
        let front = self.foreground(cx, "terminal_settings").await?;
        let result = self.terminal_settings_steps(cx, steps).await;
        drop(front);
        result
    }

    async fn terminal_settings_steps(&self, cx: &mut AsyncApp, steps: &mut Steps) -> Result<()> {
        if cx.update(|cx| self.active_terminal(cx)).is_none() {
            self.dispatch(cx, ToggleTerminalPanel)?;
        }
        let open = self
            .wait_for(cx, Duration::from_secs(5), |shell, cx| {
                shell.read(cx).terminal().read(cx).active_key().is_some()
            })
            .await;
        let style =
            |cx: &mut AsyncApp| cx.update(|cx| crate::terminal::screen::TerminalScreen::style(cx));

        self.neutral_prompt_for_shots(cx).await;
        let before = style(cx);
        cx.update(|cx| {
            crate::settings::update(cx, |s| {
                s.terminal.scheme = TerminalScheme::Dracula;
                s.terminal.mode = TerminalMode::Dark;
                s.terminal.font_size = 18.;
                s.terminal.line_height = 1.5;
                s.terminal.ligatures = true;
                s.terminal.higher_contrast = false;
                s.terminal.cursor = TerminalCursor::Block;
            })
        });
        self.pause(cx, Duration::from_millis(400)).await;
        let after = style(cx);
        steps.check(
            "Settings › Terminal redraws the open terminal: scheme, size, line height, ligatures and contrast",
            open && after.colors != before.colors
                && f32::from(after.font_size) == 18.
                && f32::from(after.line_height) == 27.
                && after.minimum_contrast == 1.
                && after.font.features != before.font.features,
            json!({ "open": open, "size": f32::from(after.font_size), "line": f32::from(after.line_height) }),
        );

        self.terminal_shot(cx, "settings-dracula").await?;
        cx.update(|cx| crate::settings::update(cx, |s| s.terminal.mode = TerminalMode::Light));
        self.pause(cx, Duration::from_millis(400)).await;
        let light = style(cx);
        steps.check(
            "Always light draws the scheme's light form whatever the app's appearance",
            light.colors.kind == lattice_ui::Appearance::Light && light.colors != after.colors,
            json!({ "kind": format!("{:?}", light.colors.kind) }),
        );
        self.terminal_shot(cx, "settings-light").await?;

        // A shell chosen in Settings starts the next terminal only.
        let bash = lattice_core::terminal::shell_choices()
            .into_iter()
            .find(|choice| choice.program.ends_with("/bash"))
            .map(|choice| choice.program);
        if let Some(program) = bash {
            cx.update(|cx| crate::settings::update(cx, |s| s.terminal.shell = program.clone()));
            self.dispatch(cx, NewTerminal)?;
            self.pause(cx, Duration::from_millis(1200)).await;
            self.focus_active_terminal(cx)?;
            self.type_text(cx, "echo shell-${BASH_VERSION%%.*}-x\n")
                .await?;
            let bash_started = self
                .wait_for(cx, Duration::from_secs(5), |shell, cx| {
                    let text = super::terminal_text(shell, cx);
                    text.lines().any(|line| {
                        line.strip_prefix("shell-")
                            .and_then(|rest| rest.strip_suffix("-x"))
                            .is_some_and(|version| version.parse::<u32>().is_ok())
                    })
                })
                .await;
            steps.check(
                "after choosing bash in Settings › Terminal, a new terminal runs bash",
                bash_started,
                json!({ "program": program }),
            );
        }

        // What a restart reads: the settings as they are written, parsed back.
        let kept = cx.update(|cx| {
            let written = crate::settings::get(cx).to_value();
            let text = serde_json::to_string(&written).ok()?;
            let read = lattice_settings::Settings::from_value(&serde_json::from_str(&text).ok()?);
            Some(
                read.terminal == crate::settings::get(cx).terminal
                    && read.terminal.line_height == 1.5,
            )
        });
        steps.check(
            "the terminal choices are in the written settings and read back as they were",
            kept == Some(true),
            json!({ "kept": kept }),
        );

        // The page itself, every row drawn.
        cx.update(|cx| {
            crate::settings::update(cx, |s| {
                s.terminal.mode = TerminalMode::FollowApp;
                s.terminal.scheme = TerminalScheme::Nord;
            })
        });
        self.with_window(cx, |shell, window, cx| {
            shell.update(cx, |shell, cx| {
                shell.open_settings(Some(SettingsTab::Terminal), window, cx)
            })
        })?;
        let opened = self
            .wait_for(cx, Duration::from_secs(3), |shell, cx| {
                shell.read(cx).settings.is_some()
            })
            .await;
        self.pause(cx, Duration::from_millis(600)).await;
        let drawn = cx.update(|cx| {
            self.shell
                .read(cx)
                .settings
                .as_ref()
                .map(|dialog| {
                    dialog
                        .read(cx)
                        .drawn_rows()
                        .iter()
                        .map(|row| row.to_string())
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default()
        });
        let wanted = [
            "terminal-scheme",
            "terminal-mode",
            "terminal-contrast",
            "terminal-font",
            "terminal-font-size",
            "terminal-line-height",
            "terminal-ligatures",
            "terminal-cursor",
            "terminal-cursor-blink",
            "terminal-shell",
            "terminal-login",
            "terminal-start",
            "terminal-scrollback",
            "terminal-copy-on-select",
        ];
        let missing: Vec<&str> = wanted
            .into_iter()
            .filter(|id| !drawn.iter().any(|row| row == id))
            .collect();
        steps.check(
            "Settings › Terminal draws every row",
            opened && missing.is_empty(),
            json!({ "missing": missing, "drawn": drawn }),
        );
        if let Some(dir) = std::env::var_os("LATTICE_TERMINAL_SHOTS") {
            let out = std::path::Path::new(&dir).join("terminal-settings-page.png");
            self.capture(cx, &out.to_string_lossy()).await?;
        }
        cx.update(|cx| self.shell.update(cx, |shell, cx| shell.close_settings(cx)));

        cx.update(|cx| crate::settings::update(cx, |s| s.terminal = Default::default()));
        self.pause(cx, Duration::from_millis(300)).await;
        Ok(())
    }
}
