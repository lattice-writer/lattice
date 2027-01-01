//! The `latex_visual` module's checks of what the Visual page runs beside
//! its drawing (`editor_panel/latex_visual_events.rs`,
//! `structured/latex_services.rs`):
//!
//! - the outline rail stands over the page's right edge, with a mark for
//!   each of the document's sections (a file outside the manuscript has its
//!   own outline, and a rail needs two marks), as over the source;
//! - a local annotation on the file is marked in the page, with its
//!   numbered pin in the gutter, as in the source, and its mark goes once
//!   it is resolved (`editor_panel/latex_visual_events.rs`);
//! - the note opens the braces of the bold run it quotes, which moves the
//!   inline maths after it along the line: the line is painted where it now
//!   lies.

#![cfg(target_os = "macos")]

use std::{path::Path, time::Duration};

use anyhow::{Context as _, Result};
use gpui::{AsyncApp, Entity};
use lattice_webview::Island;
use serde_json::{Value, json};

use super::{Run, Steps};
use crate::annotations::{model, store};
use crate::native;

/// The rail and its marks, as one JSON object.
const COMPANIONS: &str = "JSON.stringify({ \
     rail: !!document.querySelector('.source-editor > .latex-outline-rail'), \
     marks: document.querySelectorAll('.latex-outline-rail-marks > *').length })";

impl Run {
    /// The rail over the page.
    pub(super) async fn latex_visual_companions(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        island: &Entity<Island>,
    ) -> Result<()> {
        // The outline comes from the shell's read of the manuscript, a
        // moment late.
        let mut facts = Value::Null;
        let started = std::time::Instant::now();
        while started.elapsed() < Duration::from_secs(15) {
            facts = self.evaluate(cx, island, COMPANIONS).await;
            if facts["rail"] == true && facts["marks"].as_u64().is_some_and(|marks| marks > 0) {
                break;
            }
            self.real_time(cx, Duration::from_millis(250), "companion rail poll tick")
                .await;
        }
        steps.check(
            "the outline rail stands over the Visual page with its sections' marks, as over the source",
            facts["rail"] == true && facts["marks"].as_u64().is_some_and(|marks| marks > 0),
            json!({ "rail": facts["rail"], "marks": facts["marks"] }),
        );
        Ok(())
    }

    /// A note on `quote` in the file at `path`, a file at the project's
    /// root, added through the project's annotations, marked and pinned in
    /// the page; resolved, its mark goes.
    pub(super) async fn latex_visual_annotation(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        island: &Entity<Island>,
        path: &Path,
        quote: &str,
    ) -> Result<()> {
        let root = path.parent().unwrap_or(Path::new("/"));
        let relative = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        let text = std::fs::read_to_string(path)?;
        let start = text.find(quote).unwrap_or(0);
        let id = cx.update(|cx| {
            let author = store::author(root, cx);
            let note = model::new_note(
                relative,
                &text,
                start,
                start + quote.len(),
                "Check this.",
                None,
                &author,
            )?;
            store::store(cx).update(cx, |store, cx| store.add(root, note, cx))
        });
        let Some(id) = id else {
            steps.check(
                "a local annotation is added to the Visual page's file",
                false,
                json!({ "added": false }),
            );
            return Ok(());
        };
        let probe = format!(
            "JSON.stringify({{ \
             mark: document.querySelector('.cm-latex-visual .cm-annotation[data-comment-id={id:?}]')?.textContent ?? null, \
             pins: [...document.querySelectorAll('.cm-latex-visual .cm-annotation-pin')].map((pin) => pin.textContent) }})"
        );
        let mut facts = Value::Null;
        let started = std::time::Instant::now();
        while started.elapsed() < Duration::from_secs(10) {
            facts = self.evaluate(cx, island, &probe).await;
            if facts["mark"].is_string()
                && facts["pins"]
                    .as_array()
                    .is_some_and(|pins| !pins.is_empty())
            {
                break;
            }
            self.real_time(cx, Duration::from_millis(200), "annotation mark poll tick")
                .await;
        }
        steps.check(
            "a local annotation on the file is marked in the Visual page over its passage, with its numbered pin in the gutter, as in the source",
            facts["mark"].as_str().is_some_and(|mark| mark.contains(quote))
                && facts["pins"].as_array().is_some_and(|pins| !pins.is_empty()),
            json!({ "page": facts }),
        );
        self.latex_visual_painted(cx, steps, island).await?;
        // The window with the rail and the note, when
        // shots are asked for.
        self.latex_visual_shots(cx).await?;
        cx.update(|cx| {
            store::store(cx).update(cx, |store, cx| store.set_resolved(root, &id, true, cx))
        });
        let mut gone = false;
        let started = std::time::Instant::now();
        while started.elapsed() < Duration::from_secs(10) {
            gone = self.evaluate(cx, island, &probe).await["mark"].is_null();
            if gone {
                break;
            }
            self.real_time(cx, Duration::from_millis(200), "annotation mark poll tick")
                .await;
        }
        steps.check(
            "once resolved, the annotation's mark leaves the Visual page",
            gone,
            json!({ "gone": gone }),
        );
        Ok(())
    }

    /// The line with the inline maths, as the window shows it now and after
    /// the page lays itself out from nothing: WebKit can leave positioned
    /// boxes (KaTeX's) painted where they were before the line moved, while
    /// the page's own rectangles already say the new place, so only pixels
    /// tell.
    async fn latex_visual_painted(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        island: &Entity<Island>,
    ) -> Result<()> {
        const LINE: &str = "JSON.stringify((() => { \
            const line = document.querySelector('.cm-latex-visual .cm-line .lx-tex-math')?.closest('.cm-line'); \
            if (!line) return null; const r = line.getBoundingClientRect(); \
            return { x: r.left, y: r.top, width: r.width, height: r.height, braces: line.querySelectorAll('.lx-tex-brace').length }; })())";
        const RELAY: &str = "JSON.stringify((() => { const root = document.documentElement; \
            root.style.display = 'none'; void root.offsetHeight; root.style.display = ''; return true; })())";
        let line = self.evaluate(cx, island, LINE).await;
        let before = self.latex_visual_pixels(cx, island, &line).await;
        self.evaluate(cx, island, RELAY).await;
        let after = self.latex_visual_pixels(cx, island, &line).await;
        let (moved, error) = match (&before, &after) {
            (Ok(Some(before)), Ok(Some(after))) => (
                // A channel apart by more than antialiasing would put it.
                Some(
                    before
                        .pixels()
                        .zip(after.pixels())
                        .filter(|(a, b)| a.0.iter().zip(b.0).any(|(a, b)| a.abs_diff(b) > 48))
                        .count(),
                ),
                None,
            ),
            (Err(error), _) | (_, Err(error)) => (None, Some(error.to_string())),
            _ => (None, None),
        };
        let captured = !matches!((&before, &after), (Ok(None), _) | (_, Ok(None)));
        steps.check(
            "when a note opens a bold run's braces before inline maths in the Visual view, the maths is painted where the line now puts it, not where it was",
            line["braces"] == 2 && error.is_none() && moved.is_none_or(|moved| moved < 20),
            json!({
                "line": line,
                "pixels_that_moved": moved.map_or_else(
                    || json!(if captured { "not compared" } else { "skipped: the screen could not be captured" }),
                    Value::from,
                ),
                "error": error,
            }),
        );
        Ok(())
    }

    /// The pixels of `rect` (the page's CSS pixels) as the screen composes
    /// the window: an offscreen capture leaves webviews out. `None` where the
    /// screen cannot be captured.
    async fn latex_visual_pixels(
        &self,
        cx: &mut AsyncApp,
        island: &Entity<Island>,
        rect: &Value,
    ) -> Result<Option<image::RgbaImage>> {
        native::order_front(self.native(cx)?);
        // Time for the page to paint and the window server to take the frame.
        self.real_time(cx, Duration::from_millis(800), "page paint before capture")
            .await;
        let Some(window) = self.window_capture(cx).await? else {
            return Ok(None);
        };
        let width = self.with_window(cx, |_, window, _| window.viewport_size().width)?;
        let scale = f64::from(window.width()) / f64::from(f32::from(width));
        let origin = cx
            .update(|cx| island.read(cx).bounds(cx))
            .context("the page has no bounds")?
            .origin;
        let pixels = |value: f64| (value * scale).round() as u32;
        let number = |key: &str| rect[key].as_f64().context("no line with inline maths");
        Ok(Some(
            image::imageops::crop_imm(
                &window,
                pixels(f64::from(f32::from(origin.x)) + number("x")?),
                pixels(f64::from(f32::from(origin.y)) + number("y")?),
                pixels(number("width")?),
                pixels(number("height")?),
            )
            .to_image(),
        ))
    }
}
