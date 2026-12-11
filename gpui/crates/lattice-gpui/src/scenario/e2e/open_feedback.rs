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
use serde_json::{Value, json};

use super::{Run, Steps};

const NOTES: &str = "# Open timing\n\nSome **bold** text and a [link](https://example.com).\n\n| A | B |\n| - | - |\n| 1 | 2 |\n";
const PAGE: &str = "<!doctype html><title>t</title><h1>Open timing</h1><p>Hello</p>";

/// The processes of WebKit's page engine now running (`WebContent`): where
/// each island's page keeps its memory, outside this app's own process.
fn content_processes() -> std::collections::HashSet<u32> {
    let output = std::process::Command::new("/usr/bin/pgrep")
        .args(["-f", "com.apple.WebKit.WebContent"])
        .output();
    output
        .map(|output| {
            String::from_utf8_lossy(&output.stdout)
                .lines()
                .filter_map(|line| line.trim().parse().ok())
                .collect()
        })
        .unwrap_or_default()
}

/// The `footprint` of the content processes that started after `before`,
/// in MB: this run's pages, as far as other apps start none meanwhile.
fn new_content_footprint_mb(before: &std::collections::HashSet<u32>) -> Value {
    let mut total = 0.;
    let mut count = 0;
    for pid in content_processes().difference(before) {
        let Ok(output) = std::process::Command::new("/usr/bin/footprint")
            .args(["-p", &pid.to_string()])
            .output()
        else {
            continue;
        };
        let text = String::from_utf8_lossy(&output.stdout);
        let reading = text
            .lines()
            .find_map(|line| line.split("Footprint:").nth(1))
            .and_then(|rest| {
                let mut fields = rest.split_whitespace();
                let number: f64 = fields.next()?.parse().ok()?;
                Some(match fields.next()? {
                    "GB" => number * 1024.,
                    "KB" => number / 1024.,
                    "B" => number / (1024. * 1024.),
                    _ => number,
                })
            });
        if let Some(mb) = reading {
            total += mb;
            count += 1;
        }
    }
    json!({ "content_processes": count, "footprint_mb": total.round() })
}

impl Run {
    async fn open_feedback(&self, cx: &mut AsyncApp, steps: &mut Steps, root: &Path) -> Result<()> {
        let notes = root.join("e2e-open-feedback.md");
        let page = root.join("e2e-open-feedback.html");
        std::fs::write(&notes, NOTES)?;
        std::fs::write(&page, PAGE)?;

        let baseline = content_processes();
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

        let memory_one = new_content_footprint_mb(&baseline);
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
        // Hidden past the 20 s a page was kept before, so a revert to it fails.
        self.pause(cx, Duration::from_secs(21)).await;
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
        for index in 0..5 {
            let path = root.join(format!("e2e-open-feedback-{index}.md"));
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
                            format!(
                                "{:?} hibernations={}",
                                island.state(),
                                island.stats().hibernations
                            )
                        })
                })
                .collect()
        });
        let built = states
            .iter()
            .filter(|state| !state.starts_with("Hibernated"))
            .count();
        let memory_five = new_content_footprint_mb(&baseline);
        steps.check(
            "of five Markdown tabs opened in a row, the shown one and the three most recently hidden stay built",
            built == 1 + lattice_webview::KEEP_HIDDEN,
            json!({ "built_pages_of_five": built, "pages": states, "content_after_one_markdown_tab": memory_one, "content_after_seven_tabs": memory_five }),
        );

        // The page's first catalog is the app's language (`window.__latticeLocale`).
        cx.update(|cx| {
            crate::settings::update_appearance(cx, |a| {
                a.interface_language = lattice_settings::InterfaceLanguage::ZhCn
            })
        });
        let zh_path = root.join("e2e-open-feedback-zh.md");
        std::fs::write(&zh_path, NOTES)?;
        let started = Instant::now();
        let zh = self.open(cx, &zh_path, None)?;
        let zh_ms = self
            .time_until(cx, started, |cx| {
                zh.read(cx)
                    .markdown_document()
                    .is_some_and(|document| document.read(cx).is_drawn())
            })
            .await;
        cx.update(|cx| {
            crate::settings::update_appearance(cx, |a| {
                a.interface_language = lattice_settings::InterfaceLanguage::En
            })
        });
        steps.check(
            "a Markdown file opened with the Chinese interface draws within 20 s",
            zh_ms.is_some(),
            json!({ "zh_markdown_open_to_drawn_ms": zh_ms }),
        );
        extra.push((zh_path, zh));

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
    /// drawn), and kept as `open-feedback-<name>-first.png` under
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
                let path = Path::new(&dir).join(format!("open-feedback-{name}-first.png"));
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

/// This file's registration as the e2e module `open_feedback` (`registry.rs`).
pub(super) const MODULE: super::registry::Module = super::registry::Module {
    after: super::registry::After::Repair,
    rank: 62,
    needs: &[],
    setup: false,
    covers: &[
        "gpui/crates/lattice-gpui/src/structured.rs",
        "gpui/crates/lattice-gpui/src/structured/skeleton.rs",
        "gpui/crates/lattice-gpui/src/html_preview.rs",
        "gpui/crates/lattice-webview/",
        "gpui/islands/",
    ],
    run: |run, cx, steps, fixture| Box::pin(run.open_feedback(cx, steps, &fixture.root)),
};
