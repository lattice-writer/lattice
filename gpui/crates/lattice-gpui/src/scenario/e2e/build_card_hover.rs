//! The build card's messages light under the pointer all the way down. The
//! fill was laid over the scrolling list's viewport and scrolled away with
//! the content, so a list longer than the card (168px floating) left every
//! message below its first screenful dark, as Settings' sections were
//! (lattice#1507).
//!
//! The card is given a long list of warnings without a build, then the
//! pointer and the wheel are native ones, through the window. With
//! `LATTICE_E2E_SHOTS=DIR` the first and the last message are saved
//! hovered, in light and dark, as `build-card-hover-<row>-<theme>.png`.

#![cfg(unix)]

use std::{collections::HashMap, time::Duration};

use anyhow::Result;
use gpui::{AsyncApp, Bounds, Pixels, px};
use lattice_core::{latex::BuildResult, models::Diagnostic};
use lattice_settings::ThemePreference;
use serde_json::json;

use super::{super::Run, Steps};
use crate::{native, settings};

/// Enough one-line messages to overflow the floating card's 168px list.
const MESSAGES: u32 = 16;

const SETTLE: Duration = Duration::from_millis(250);

fn near(fill: Option<Bounds<Pixels>>, row: Bounds<Pixels>) -> bool {
    fill.is_some_and(|fill| {
        (f32::from(fill.origin.y) - f32::from(row.origin.y)).abs() < 1.
            && (f32::from(fill.size.height) - f32::from(row.size.height)).abs() < 1.
    })
}

fn long_result() -> BuildResult {
    BuildResult {
        // A failed build's card floats over the PDF; a clean one's docks.
        success: false,
        has_pdf: true,
        log: String::new(),
        duration_ms: 400,
        diagnostics: (1..=MESSAGES)
            .map(|line| Diagnostic {
                file: Some("chapters/intro.tex".into()),
                line: Some(line),
                column: None,
                end_line: None,
                end_column: None,
                level: "warning".into(),
                message: format!("Reference `sec:missing-{line}' on page 1 undefined"),
                code: None,
                params: Default::default(),
            })
            .collect(),
        root_document: "main.tex".into(),
        one_off: false,
        venue: None,
        steps: Vec::new(),
        pages: None,
        synctex: Some(true),
        outputs: Vec::new(),
        unchanged: false,
        aux_folder: String::new(),
    }
}

impl Run {
    pub(super) async fn build_card_hover(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
    ) -> Result<()> {
        let theme = cx.update(|cx| settings::get(cx).theme_preference);
        let result = self.build_card_hover_steps(cx, steps).await;
        cx.update(|cx| settings::update(cx, |s| s.theme_preference = theme));
        // A real build puts the card and the chip back as the project has
        // them.
        self.build(cx).await.ok();
        result
    }

    async fn build_card_hover_steps(&self, cx: &mut AsyncApp, steps: &mut Steps) -> Result<()> {
        // A build brings the PDF, which the card floats over, on screen.
        self.build(cx).await?;
        let panel = cx.update(|cx| self.shell.read(cx).build_panel().clone());
        cx.update(|cx| {
            panel.update(cx, |panel, cx| {
                panel.finished(&long_result(), true, false, HashMap::new(), cx);
                panel.set_tab(crate::build_panel::OutputTab::Messages, cx);
                panel.reveal(cx);
            })
        });
        let snapshot = |cx: &mut AsyncApp| {
            cx.update(|cx| panel.read(cx).card_hover_snapshot(cx).unwrap_or_default())
        };
        let drawn = self
            .wait_for(cx, Duration::from_secs(3), |shell, cx| {
                shell
                    .read(cx)
                    .build_panel()
                    .read(cx)
                    .card_hover_snapshot(cx)
                    .is_some_and(|snapshot| snapshot.rows.len() == MESSAGES as usize)
            })
            .await;
        let docked = cx.update(|cx| panel.read(cx).docked());
        let rows = snapshot(cx).rows;
        let first = rows.first().map(|(ix, bounds, _)| (*ix, *bounds));
        let last = rows.last().map(|(ix, bounds, _)| (*ix, *bounds));
        let Some(((first, first_bounds), (last, last_bounds))) =
            first.zip(last).filter(|_| drawn && !docked)
        else {
            steps.check(
                "the floating build card draws a long list of messages into its fluid hover",
                false,
                json!({
                    "rows": rows.len(),
                    "docked": docked,
                    "pdf_on_screen": cx.update(|cx| self.shell.read(cx).view_on_screen("pdf", cx)),
                }),
            );
            return Ok(());
        };
        steps.check(
            "the build card's messages run past its first screenful",
            last_bounds.top() - first_bounds.top() > px(168.),
            json!({ "first": format!("{first_bounds:?}"), "last": format!("{last_bounds:?}") }),
        );

        let native = self.native(cx)?;
        let _front = self.focused(cx, "build_card_hover").await?;
        let away = gpui::point(first_bounds.left() - px(60.), first_bounds.center().y);
        native::send_mouse(native, native::Mouse::Moved, away)?;
        self.pause(cx, SETTLE).await;
        native::send_mouse(native, native::Mouse::Moved, first_bounds.center())?;
        self.pause(cx, SETTLE).await;
        let on_first = snapshot(cx);
        steps.check(
            "the pointer over the build card's first message lights it",
            on_first.lit == Some(first) && near(on_first.fill, first_bounds),
            json!({ "lit": on_first.lit, "fill": format!("{:?}", on_first.fill) }),
        );

        // To the list's end by the wheel, as a hand would.
        let wheel_at = first_bounds.center();
        for _ in 0..4 {
            native::send_wheel(native, wheel_at, -400)?;
            self.pause(cx, SETTLE).await;
        }
        let scrolled = snapshot(cx)
            .rows
            .iter()
            .find(|(ix, _, _)| *ix == last)
            .map(|(_, bounds, _)| *bounds)
            .unwrap_or(last_bounds);
        native::send_mouse(native, native::Mouse::Moved, away)?;
        self.pause(cx, SETTLE).await;
        native::send_mouse(native, native::Mouse::Moved, scrolled.center())?;
        self.pause(cx, SETTLE).await;
        let on_last = snapshot(cx);
        steps.check(
            "scrolled to its end, the build card's last message lights under the pointer as the \
             first does",
            scrolled.top() < last_bounds.top()
                && on_last.lit == Some(last)
                && near(on_last.fill, scrolled),
            json!({
                "row": format!("{scrolled:?}"),
                "lit": on_last.lit,
                "index": last,
                "fill": format!("{:?}", on_last.fill),
            }),
        );

        if let Some(dir) = std::env::var_os("LATTICE_E2E_SHOTS") {
            std::fs::create_dir_all(&dir)?;
            for (theme, theme_name) in [
                (ThemePreference::Light, "light"),
                (ThemePreference::Dark, "dark"),
            ] {
                cx.update(|cx| settings::update(cx, |s| s.theme_preference = theme));
                self.pause(cx, Duration::from_millis(300)).await;
                for (ix, name) in [(last, "last"), (first, "first")] {
                    let row = snapshot(cx)
                        .rows
                        .iter()
                        .find(|(each, _, _)| *each == ix)
                        .map(|(_, bounds, _)| *bounds);
                    let Some(mut row) = row else { continue };
                    if ix == first {
                        for _ in 0..4 {
                            native::send_wheel(native, scrolled.center(), 400)?;
                            self.pause(cx, SETTLE).await;
                        }
                        row = snapshot(cx)
                            .rows
                            .iter()
                            .find(|(each, _, _)| *each == ix)
                            .map_or(row, |(_, bounds, _)| *bounds);
                    }
                    native::send_mouse(native, native::Mouse::Moved, away)?;
                    self.pause(cx, SETTLE).await;
                    native::send_mouse(native, native::Mouse::Moved, row.center())?;
                    self.pause(cx, SETTLE).await;
                    let out = std::path::Path::new(&dir)
                        .join(format!("build-card-hover-{name}-{theme_name}.png"))
                        .display()
                        .to_string();
                    self.capture(cx, &out).await?;
                }
                for _ in 0..4 {
                    native::send_wheel(native, wheel_at, -400)?;
                    self.pause(cx, SETTLE).await;
                }
            }
        }
        native::send_mouse(native, native::Mouse::Moved, away)?;
        Ok(())
    }
}

/// This file's registration as the e2e module `build_card_hover`
/// (`registry.rs`).
pub(super) const MODULE: super::registry::Module = super::registry::Module {
    after: super::registry::After::Terminal,
    rank: 64,
    needs: &[],
    setup: true,
    covers: &[
        "gpui/crates/lattice-gpui/src/build/card.rs",
        "gpui/crates/lattice-gpui/src/build_panel.rs",
    ],
    run: |run, cx, steps, _| Box::pin(run.build_card_hover(cx, steps)),
};
