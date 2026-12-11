//! How long a Markdown file, and a `.tex` file in its Visual view, take to
//! open (`structured.rs`): from the open call to the page's own drawn signal
//! (`doc:drawn`, `islands/shared/drawn.ts`), with the page's ready message
//! (`IslandEvent::Ready`) between, for the before and after of a change to
//! how pages open.
//!
//! Each kind is opened three times after a pause, as a writer opens one file
//! and then another a while later (the window's page built ahead, from
//! `lattice_webview::prewarm`, is ready by then), and once right after
//! another, before the next page is built ahead. Every open must draw within
//! 20 s with the document on the page when it says so; the numbers go in the
//! steps' detail. Then a page holding the keyboard must keep it while the
//! window builds its next page ahead, and last, choosing the source view for
//! Markdown and for `.tex` files must let the window's pages built ahead go,
//! with the memory they held.

#![cfg(target_os = "macos")]

use std::{
    path::Path,
    time::{Duration, Instant},
};

use anyhow::Result;
use gpui::{AsyncApp, Entity};
use serde_json::{Value, json};

use super::Steps;
use crate::{
    editor_panel::{DocumentView, EditorPanel, choose_latex_view},
    scenario::Run,
    structured::StructuredDocument,
};
use lattice_settings::{LatexView, MarkdownView};

const NOTES: &str = "# Open timing\n\nSome **bold** text, a [link](https://example.com) and $x^2$.\n\n| A | B |\n| - | - |\n| 1 | 2 |\n";
const CHAPTER: &str = "\\section{Open timing}\n\nSome \\textbf{bold} text and $x^2$.\n";

/// Whether the page's editor holds the opened document's heading.
const SHOWS_DOCUMENT: &str = "JSON.stringify(((document.querySelector('.ProseMirror') \
    || document.querySelector('.cm-content') || document.body).textContent || '') \
    .includes('Open timing'))";

/// How long a writer is taken to pause between two files.
const BETWEEN_FILES: Duration = Duration::from_secs(5);

#[derive(Clone, Copy)]
enum Kind {
    Markdown,
    LatexVisual,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Markdown => "Markdown",
            Kind::LatexVisual => "LaTeX Visual",
        }
    }

    fn file(self, root: &Path, index: usize) -> std::io::Result<std::path::PathBuf> {
        let (extension, text) = match self {
            Kind::Markdown => ("md", NOTES),
            Kind::LatexVisual => ("tex", CHAPTER),
        };
        let path = root.join(format!("e2e-open-timing-{index}.{extension}"));
        std::fs::write(&path, text)?;
        Ok(path)
    }

    fn document(
        self,
        panel: &Entity<EditorPanel>,
        cx: &gpui::App,
    ) -> Option<Entity<StructuredDocument>> {
        let panel = panel.read(cx);
        match self {
            Kind::Markdown => panel.markdown_document(),
            Kind::LatexVisual => panel.latex_visual_document(),
        }
        .cloned()
    }
}

/// One open, timed from the open call.
struct Opened {
    ready_ms: Option<u64>,
    drawn_ms: Option<u64>,
    shows_document: bool,
    prewarmed: bool,
}

impl Run {
    async fn open_timing(&self, cx: &mut AsyncApp, steps: &mut Steps, root: &Path) -> Result<()> {
        // Markdown in Split, as it opens until another view is chosen, and
        // `.tex` files in Visual; both put back at the end.
        let was = cx.update(|cx| {
            let settings = crate::settings::get(cx);
            (settings.latex_view, settings.markdown_view)
        });
        cx.update(|cx| {
            choose_latex_view(LatexView::Visual, cx);
            if was.1 != MarkdownView::Split {
                crate::settings::update(cx, |settings| {
                    settings.markdown_view = MarkdownView::Split
                });
            }
        });
        let mut index = 0;
        for kind in [Kind::Markdown, Kind::LatexVisual] {
            let mut paused = Vec::new();
            for _ in 0..3 {
                self.pause(cx, BETWEEN_FILES).await;
                paused.push(self.timed_open(cx, kind, root, index).await?);
                index += 1;
            }
            let at_once = self.timed_open(cx, kind, root, index).await?;
            index += 1;
            let all = paused.iter().chain([&at_once]);
            let ok = all
                .clone()
                .all(|open| open.drawn_ms.is_some() && open.shows_document);
            let row = |open: &Opened| {
                json!({
                    "open_to_ready_ms": open.ready_ms,
                    "open_to_drawn_ms": open.drawn_ms,
                    "shows_document": open.shows_document,
                    "took_page_built_ahead": open.prewarmed,
                })
            };
            steps.check(
                &format!(
                    "a {} file opened after a pause and right after another draws within 20 s, with its document on the page",
                    kind.name()
                ),
                ok,
                json!({
                    "after_a_pause": paused.iter().map(row).collect::<Vec<_>>(),
                    "right_after_another": row(&at_once),
                    "median_open_to_drawn_ms_after_a_pause": median(paused.iter().filter_map(|open| open.drawn_ms)),
                }),
            );
        }

        // The window builds its next page ahead a moment after each open,
        // while the page just opened may already be typed in.
        let path = Kind::Markdown.file(root, index)?;
        index += 1;
        let panel = self.open(cx, &path, None)?;
        let opened = self
            .until_drawn(cx, Kind::Markdown, &panel, Instant::now())
            .await;
        let island = cx.update(|cx| {
            Kind::Markdown
                .document(&panel, cx)
                .and_then(|document| document.read(cx).island().cloned())
        });
        let mut keyboard = (false, false);
        if let Some(island) = island.filter(|_| opened.drawn_ms.is_some()) {
            self.with_window(cx, |_, window, cx| {
                island.update(cx, |island, cx| island.focus_page(window, cx))
            })?;
            self.pause(cx, Duration::from_millis(300)).await;
            keyboard.0 = cx.update(|cx| island.read(cx).holds_keyboard(cx));
            self.with_window(cx, |_, window, cx| {
                crate::structured::prewarm_pages(window, cx)
            })?;
            self.pause(cx, Duration::from_millis(300)).await;
            keyboard.1 = cx.update(|cx| island.read(cx).holds_keyboard(cx));
        }
        steps.check(
            "a Markdown page holding the keyboard keeps it while the window builds its next page ahead",
            keyboard == (true, true),
            json!({ "holds_keyboard_before": keyboard.0, "holds_keyboard_after": keyboard.1 }),
        );

        // Choosing the source view for Markdown files (from this file's
        // strip) and for `.tex` files lets the pages built ahead for them
        // go, and with them the WebKit page processes' memory.
        self.pause(cx, BETWEEN_FILES).await;
        let built_ahead = self.with_window(cx, |_, window, cx| {
            lattice_webview::spares_in(window.window_handle(), cx)
        })?;
        let with_pages = web_content_memory();
        {
            let panel = panel.clone();
            self.with_window(cx, move |_, window, cx| {
                panel.update(cx, |panel, cx| {
                    panel.set_document_view(DocumentView::Source, window, cx)
                })
            })?;
        }
        cx.update(|cx| choose_latex_view(LatexView::Source, cx));
        self.pause(cx, Duration::from_secs(2)).await;
        let left = self.with_window(cx, |_, window, cx| {
            lattice_webview::spares_in(window.window_handle(), cx)
        })?;
        let without = web_content_memory();
        steps.check(
            "choosing the source view for Markdown and for .tex files lets the window's pages built ahead go",
            built_ahead.iter().any(|entry| entry == "markdown/index.html")
                && built_ahead.iter().any(|entry| entry == "latex/index.html")
                && left.is_empty(),
            json!({
                "built_ahead": built_ahead,
                "after_choosing_source": left,
                "web_content_with_pages_built_ahead": with_pages,
                "web_content_without": without,
            }),
        );
        self.close_panel(cx, &panel).await?;

        cx.update(|cx| {
            choose_latex_view(was.0, cx);
            crate::settings::update(cx, |settings| settings.markdown_view = was.1);
        });
        for index in 0..index {
            for extension in ["md", "tex"] {
                std::fs::remove_file(root.join(format!("e2e-open-timing-{index}.{extension}")))
                    .ok();
            }
        }
        Ok(())
    }

    /// Open a new file of `kind`, time it to its page's ready message and
    /// drawn signal, read the page, and close it again.
    async fn timed_open(
        &self,
        cx: &mut AsyncApp,
        kind: Kind,
        root: &Path,
        index: usize,
    ) -> Result<Opened> {
        let path = kind.file(root, index)?;
        let started = Instant::now();
        let panel = self.open(cx, &path, None)?;
        let mut opened = self.until_drawn(cx, kind, &panel, started).await;
        let island = cx.update(|cx| {
            kind.document(&panel, cx)
                .and_then(|document| document.read(cx).island().cloned())
        });
        if let Some(island) = island.filter(|_| opened.drawn_ms.is_some()) {
            opened.shows_document =
                self.island_page(cx, &island, SHOWS_DOCUMENT).await == Value::Bool(true);
            opened.prewarmed = cx.update(|cx| island.read(cx).stats().prewarmed > 0);
        }
        self.close_panel(cx, &panel).await?;
        Ok(opened)
    }

    /// Wait up to 20 s for `panel`'s page of `kind` to say it has drawn,
    /// timing its ready message and drawn signal from `started`.
    async fn until_drawn(
        &self,
        cx: &mut AsyncApp,
        kind: Kind,
        panel: &Entity<EditorPanel>,
        started: Instant,
    ) -> Opened {
        let (mut ready_ms, mut drawn_ms) = (None, None);
        while started.elapsed() < Duration::from_secs(20) && drawn_ms.is_none() {
            let (ready, drawn) = cx.update(|cx| {
                let document = kind.document(panel, cx);
                let island = document
                    .as_ref()
                    .and_then(|document| document.read(cx).island().cloned());
                (
                    island.is_some_and(|island| island.read(cx).is_ready()),
                    document.is_some_and(|document| document.read(cx).is_drawn()),
                )
            });
            let elapsed = started.elapsed().as_millis() as u64;
            if ready && ready_ms.is_none() {
                ready_ms = Some(elapsed);
            }
            if drawn {
                drawn_ms = Some(elapsed);
            }
            self.pump_frame(cx);
            cx.background_executor()
                .timer(Duration::from_millis(5))
                .await;
        }
        Opened {
            ready_ms,
            drawn_ms,
            shows_document: false,
            prewarmed: false,
        }
    }

    /// What `script` gives in `island`'s page, or null after 5 s.
    async fn island_page(
        &self,
        cx: &mut AsyncApp,
        island: &Entity<lattice_webview::Island>,
        script: &str,
    ) -> Value {
        let mut receiver = cx.update(|cx| island.read(cx).evaluate(script, cx));
        let started = Instant::now();
        loop {
            match receiver.try_recv() {
                Ok(Some(text)) => {
                    let value: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
                    return match &value {
                        Value::String(inner) => serde_json::from_str(inner).unwrap_or(value),
                        _ => value,
                    };
                }
                Ok(None) if started.elapsed() < Duration::from_secs(5) => {
                    self.pause(cx, Duration::from_millis(20)).await;
                }
                _ => return Value::Null,
            }
        }
    }
}

fn median(values: impl Iterator<Item = u64>) -> Option<u64> {
    let mut values: Vec<u64> = values.collect();
    values.sort_unstable();
    values.get(values.len() / 2).copied()
}

/// How many WebKit page processes run on this Mac, and their resident memory
/// in MB: other apps' too, so only a difference between two readings a
/// moment apart says something.
fn web_content_memory() -> Value {
    let Ok(output) = std::process::Command::new("/bin/ps")
        .args(["-axo", "rss=,comm="])
        .output()
    else {
        return Value::Null;
    };
    let (mut count, mut kib) = (0u64, 0u64);
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        let mut fields = line.split_whitespace();
        let (Some(rss), Some(command)) = (fields.next(), fields.next()) else {
            continue;
        };
        if command.ends_with("com.apple.WebKit.WebContent") {
            count += 1;
            kib += rss.parse::<u64>().unwrap_or(0);
        }
    }
    json!({ "processes": count, "resident_mb": kib / 1024 })
}

/// This file's registration as the e2e module `open_timing` (`registry.rs`).
pub(super) const MODULE: super::registry::Module = super::registry::Module {
    after: super::registry::After::Repair,
    rank: 61,
    needs: &[],
    setup: false,
    covers: &[
        "gpui/crates/lattice-gpui/src/structured.rs",
        "gpui/crates/lattice-webview/",
        "gpui/islands/markdown/",
        "gpui/islands/latex/",
        "gpui/islands/shared/",
    ],
    run: |run, cx, steps, fixture| Box::pin(run.open_timing(cx, steps, &fixture.root)),
};
