//! How long a document page takes to open (`structured.rs`, `html_preview.rs`),
//! measured from the open call to the page's own "drawn" signal, and what
//! switching back to a page left a moment ago costs:
//!
//! - a Markdown file and an HTML file each draw within 20 s of being opened;
//! - the Markdown tab shown again after another file was opened over it is
//!   still drawn at once, on the page it had (no teardown, no skeleton);
//! - with five more Markdown tabs opened in a row, only the shown page and
//!   the three most recently hidden ones stay built, and the process's memory is recorded.
//!
//! Each run prints the numbers in the step's detail, for the before and after
//! of a change to how pages open.

#![cfg(target_os = "macos")]

use std::{
    path::Path,
    time::{Duration, Instant},
};

use anyhow::Result;
use gpui::AsyncApp;
use serde_json::json;

use super::{Run, Steps};

const NOTES: &str = "# Open timing\n\nSome **bold** text and a [link](https://example.com).\n\n| A | B |\n| - | - |\n| 1 | 2 |\n";
const PAGE: &str = "<!doctype html><title>t</title><h1>Open timing</h1><p>Hello</p>";

/// The process's `footprint` total, as the tool prints it, for the memory a
/// step costs.
fn footprint_total() -> serde_json::Value {
    super::super::measure::footprint()
        .get("footprint")
        .cloned()
        .unwrap_or(serde_json::Value::Null)
}

impl Run {
    async fn open_timing(&self, cx: &mut AsyncApp, steps: &mut Steps, root: &Path) -> Result<()> {
        let notes = root.join("e2e-open-timing.md");
        let page = root.join("e2e-open-timing.html");
        std::fs::write(&notes, NOTES)?;
        std::fs::write(&page, PAGE)?;

        let started = Instant::now();
        let panel = self.open(cx, &notes, None)?;
        #[cfg_attr(not(feature = "offscreen-shots"), allow(unused_variables))]
        let markdown_ink = self.first_frame_ink(cx, "markdown").await;
        let markdown_ms = self
            .time_until(cx, started, |cx| {
                panel
                    .read(cx)
                    .markdown_document()
                    .is_some_and(|document| document.read(cx).is_drawn())
            })
            .await;
        steps.check(
            "a Markdown file's page draws within 20 s of opening it",
            markdown_ms.is_some(),
            json!({ "markdown_open_to_drawn_ms": markdown_ms }),
        );

        #[cfg(feature = "offscreen-shots")]
        steps.check(
            "the first frame after opening a Markdown file shows its skeleton, not an empty pane",
            markdown_ink.is_some_and(|ink| ink > 500),
            json!({ "pane_pixels_off_ground": markdown_ink }),
        );

        let started = Instant::now();
        let html = self.open(cx, &page, None)?;
        let html_ms = self
            .time_until(cx, started, |cx| {
                html.read(cx)
                    .html_preview()
                    .is_some_and(|preview| preview.read(cx).is_loaded())
            })
            .await;
        steps.check(
            "an HTML file's preview draws within 20 s of opening it",
            html_ms.is_some(),
            json!({ "html_open_to_drawn_ms": html_ms }),
        );

        // Back to the Markdown tab.
        let hibernations = |cx: &mut gpui::App| {
            panel
                .read(cx)
                .markdown_document()
                .and_then(|document| document.read(cx).island().cloned())
                .map(|island| island.read(cx).stats().hibernations)
        };
        let before = cx.update(|cx| hibernations(cx));
        let started = Instant::now();
        let again = self.open(cx, &notes, None)?;
        let drawn_at_once = cx.update(|cx| {
            again
                .read(cx)
                .markdown_document()
                .is_some_and(|document| document.read(cx).is_drawn())
        });
        let back_ms = started.elapsed().as_millis() as u64;
        let after = cx.update(|cx| hibernations(cx));
        steps.check(
            "the Markdown tab shown again keeps its page, drawn, without a rebuild",
            drawn_at_once && before.is_some() && before == after,
            json!({ "drawn_at_once": drawn_at_once, "back_to_tab_ms": back_ms, "hibernations_before": before, "hibernations_after": after }),
        );

        // Many documents: only the newest few hidden pages stay built.
        let mut extra = Vec::new();
        let memory_before = footprint_total();
        for index in 0..5 {
            let path = root.join(format!("e2e-open-timing-{index}.md"));
            std::fs::write(&path, NOTES)?;
            let panel = self.open(cx, &path, None)?;
            self.time_until(cx, Instant::now(), |cx| {
                panel
                    .read(cx)
                    .markdown_document()
                    .is_some_and(|document| document.read(cx).is_drawn())
            })
            .await;
            extra.push((path, panel));
        }
        // The newest hide's trim runs after its update, a frame later.
        self.pause(cx, Duration::from_millis(500)).await;
        let states: Vec<String> = cx.update(|cx| {
            extra
                .iter()
                .map(|(_, panel)| panel)
                .map(|panel| {
                    panel
                        .read(cx)
                        .markdown_document()
                        .and_then(|document| document.read(cx).island().cloned())
                        .map_or("none".to_string(), |island| {
                            let island = island.read(cx);
                            format!("{:?} hibernations={}", island.state(), island.stats().hibernations)
                        })
                })
                .collect()
        });
        let built = states.iter().filter(|state| !state.starts_with("Hibernated")).count();
        let memory_five = footprint_total();
        steps.check(
            "of five Markdown tabs opened in a row, the shown one and the three most recently hidden stay built",
            built == 1 + lattice_webview::KEEP_HIDDEN,
            json!({ "built_pages_of_five": built, "pages": states, "footprint_before": memory_before, "footprint_with_five_more_tabs": memory_five }),
        );

        // Done: close the tabs and leave the project as it was.
        let editors: Vec<_> = [again, html]
            .into_iter()
            .chain(extra.iter().map(|(_, panel)| panel.clone()))
            .collect();
        for editor in editors {
            self.with_window(cx, move |shell, _, cx| {
                shell.update(cx, |shell, cx| {
                    if let Some(view) = shell.view_of_editor(&editor) {
                        shell.engine_do(cx, |engine| engine.close(&view));
                    }
                });
            })?;
        }
        std::fs::remove_file(&notes).ok();
        std::fs::remove_file(&page).ok();
        for (path, _) in &extra {
            std::fs::remove_file(path).ok();
        }
        Ok(())
    }

    /// The pixels of the document pane in the first frame drawn after an
    /// open that differ from the pane's ground: the skeleton's lines, or none
    /// in an empty pane. The frame is drawn and read back at once, with no
    /// wait (`capture` waits for the PDF and would show the page already
    /// drawn), and kept as `open-timing-<name>-first.png` under
    /// `LATTICE_E2E_SHOTS`.
    async fn first_frame_ink(&self, cx: &mut AsyncApp, name: &str) -> Option<usize> {
        #[cfg(feature = "offscreen-shots")]
        {
            let image = self
                .with_window(cx, |_, window, cx| {
                    window.refresh();
                    let _ = window.draw(cx);
                    window.render_to_image()
                })
                .ok()?
                .ok()?;
            if let Some(dir) = std::env::var_os("LATTICE_E2E_SHOTS") {
                let path = Path::new(&dir).join(format!("open-timing-{name}-first.png"));
                image.save(&path).ok();
            }
            let (width, height) = (image.width(), image.height());
            // The right half of the editor pane (a Split view's preview), below
            // its toolbar and above its status bar.
            let ground = *image.get_pixel(width * 52 / 100, height * 95 / 100);
            let differs = |a: u8, b: u8| a.abs_diff(b) > 6;
            Some(
                (height * 15 / 100..height * 85 / 100)
                    .flat_map(|y| (width * 45 / 100..width * 60 / 100).map(move |x| (x, y)))
                    .filter(|&(x, y)| {
                        let pixel = image.get_pixel(x, y);
                        (0..3).any(|channel| differs(pixel[channel], ground[channel]))
                    })
                    .count(),
            )
        }
        #[cfg(not(feature = "offscreen-shots"))]
        {
            let _ = (cx, name);
            None
        }
    }

    /// Milliseconds from `started` until `done`, polled every 10 ms, or none
    /// after 20 s.
    async fn time_until(
        &self,
        cx: &mut AsyncApp,
        started: Instant,
        done: impl Fn(&mut gpui::App) -> bool,
    ) -> Option<u64> {
        while started.elapsed() < Duration::from_secs(20) {
            if cx.update(|cx| done(cx)) {
                return Some(started.elapsed().as_millis() as u64);
            }
            self.pump_frame(cx);
            self.pause(cx, Duration::from_millis(10)).await;
        }
        None
    }
}

/// This file's registration as the e2e module `open_timing` (`registry.rs`).
pub(super) const MODULE: super::registry::Module = super::registry::Module {
    after: super::registry::After::Repair,
    rank: 61,
    needs: &[],
    setup: false,
    covers: &[
        "gpui/crates/lattice-gpui/src/structured.rs",
        "gpui/crates/lattice-gpui/src/structured/skeleton.rs",
        "gpui/crates/lattice-gpui/src/html_preview.rs",
        "gpui/crates/lattice-webview/",
        "gpui/islands/",
    ],
    run: |run, cx, steps, fixture| Box::pin(run.open_timing(cx, steps, &fixture.root)),
};
