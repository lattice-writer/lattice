//! A note on a whole block of a Markdown page (`source-overlays.ts`,
//! `chrome/block-menu.tsx` in the engine): a picture and an HTML page, each
//! chosen by its grip, annotated from the first item of the grip's menu and
//! saved into `.research/annotations.json`; then framed whole, its pin in
//! the margin, and the number clear of the block's grip.
//!
//! The page is driven by events of its own document: the menu and the form
//! are drawn by the page, where the app's native pointer adds nothing.

#![cfg(target_os = "macos")]

use std::{path::Path, time::Duration};

use anyhow::Result;
use gpui::{AsyncApp, Entity};
use lattice_webview::Island;
use serde_json::{Value, json};

use super::{Run, Steps};

const FILE: &str = "e2e-block-notes.md";
const PAGE: &str = "e2e-block-notes.html";

const NOTES: &str = "# Blocks

- A chart under a list row.

  ![Loss](e2e-block-notes.svg)

<iframe src=\"e2e-block-notes.html\" width=\"100%\" height=\"120\"></iframe>

The end.
";

const CHART: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="320" height="120"><path d="M20 30C90 80 200 95 300 100" stroke="#1b4ac2" fill="none"/></svg>"##;

/// What the menu's item and the two blocks' notes are written with: the
/// note's words, and the block as the file writes it.
const BLOCKS: [(&str, &str, &str); 2] = [
    (
        ".lx-md-image-frame",
        "Use a log axis",
        "![Loss](e2e-block-notes.svg)",
    ),
    (
        ".lx-md-fit-box, .lx-md-iframe",
        "Label the bars",
        "<iframe src=\"e2e-block-notes.html\" width=\"100%\" height=\"120\"></iframe>",
    ),
];

/// Moves the pointer onto the block `selector` finds, so that its grip shows.
fn hover(selector: &str) -> String {
    format!(
        "(() => {{ const block = document.querySelector('{selector}'); if (!block) return false; \
         block.scrollIntoView({{ block: 'center' }}); const r = block.getBoundingClientRect(); \
         block.dispatchEvent(new MouseEvent('mousemove', {{ bubbles: true, clientX: r.left + 8, clientY: r.top + 8 }})); \
         return true; }})()"
    )
}

/// A press on the grip that is not dragged, which opens the block's menu.
const PRESS_GRIP: &str = "(() => { const grip = document.querySelector('.lx-md-block-control.is-grip'); if (!grip) return false; \
     const r = grip.getBoundingClientRect(); const at = { bubbles: true, button: 0, isPrimary: true, pointerId: 1, clientX: r.left + 4, clientY: r.top + 4 }; \
     grip.dispatchEvent(new PointerEvent('pointerdown', at)); grip.dispatchEvent(new PointerEvent('pointerup', at)); return true; })()";

const FIRST_ITEM: &str =
    "document.querySelector('[role=menu] [role=menuitem]')?.textContent ?? null";

const CHOOSE_FIRST: &str = "(() => { const item = document.querySelector('[role=menu] [role=menuitem]'); item?.click(); return !!item; })()";

/// Writes `note` into the open form and saves it with ⌘↵; false until the
/// form is there.
fn write_note(note: &str) -> String {
    format!(
        "(() => {{ const field = document.querySelector('.lx-md-comment-composer textarea'); if (!field) return false; \
         Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value').set.call(field, '{note}'); \
         field.dispatchEvent(new Event('input', {{ bubbles: true }})); \
         setTimeout(() => field.dispatchEvent(new KeyboardEvent('keydown', {{ key: 'Enter', code: 'Enter', metaKey: true, bubbles: true, cancelable: true }})), 0); \
         return true; }})()"
    )
}

/// The frames and pins drawn, and whether the grip over the first framed
/// block stands clear of every number.
const MARKS: &str = "(() => { const framed = [...document.querySelectorAll('.lx-md-comment-block')]; \
     const pins = [...document.querySelectorAll('.lx-md-margin-pin')].map((pin) => pin.getBoundingClientRect()); \
     const grip = document.querySelector('.lx-md-block-controls')?.getBoundingClientRect(); \
     return JSON.stringify({ framed: framed.length, pins: pins.length, \
       onPage: pins.every((pin) => pin.top >= 0 && pin.left >= 0), \
       clear: !grip || pins.every((pin) => grip.right <= pin.left || grip.left >= pin.right || grip.bottom <= pin.top || grip.top >= pin.bottom) }); })()";

impl Run {
    pub(super) async fn markdown_block_notes(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
    ) -> Result<()> {
        let file = root.join(".research/annotations.json");
        let original = std::fs::read(&file).ok();
        let path = root.join(FILE);
        std::fs::write(&path, NOTES)?;
        std::fs::write(root.join("e2e-block-notes.svg"), CHART)?;
        std::fs::write(root.join(PAGE), "<!doctype html><p>A small page.</p>")?;
        let panel = self.open(cx, &path, None)?;
        self.wait_for(cx, Duration::from_secs(40), |_, cx| {
            panel
                .read(cx)
                .markdown_document()
                .is_some_and(|document| document.read(cx).is_drawn())
        })
        .await;
        let island = cx.update(|cx| {
            panel
                .read(cx)
                .markdown_document()
                .and_then(|document| document.read(cx).island().cloned())
        });
        let Some(island) = island else {
            steps.check(
                "a block's grip menu annotates it",
                false,
                json!({ "drawn": false }),
            );
            return Ok(());
        };

        for (selector, note, quote) in BLOCKS {
            let hovered = self.page_answers(cx, &island, &hover(selector)).await;
            let pressed = self.page_answers(cx, &island, PRESS_GRIP).await;
            self.page_answers(cx, &island, &format!("!!({FIRST_ITEM})"))
                .await;
            let first = self.evaluate(cx, &island, FIRST_ITEM).await;
            let chosen = self.page_answers(cx, &island, CHOOSE_FIRST).await;
            let written = self.page_answers(cx, &island, &write_note(note)).await;
            let saved = self
                .wait_for(cx, Duration::from_secs(10), |_, _| {
                    saved_quote(&file, note).as_deref() == Some(quote)
                })
                .await;
            steps.check(
                "a block's grip menu has Annotate first, and its note is saved with the block's Markdown as the quote",
                hovered && pressed && chosen && written && saved && first == lattice_i18n::t!("Annotate"),
                json!({ "block": selector, "first": first, "hovered": hovered, "pressed": pressed, "chosen": chosen, "written": written, "quote": saved_quote(&file, note) }),
            );
        }

        let both = self
            .page_answers(
                cx,
                &island,
                "document.querySelectorAll('.lx-md-comment-block').length === 2 && document.querySelectorAll('.lx-md-margin-pin').length === 2",
            )
            .await;
        self.page_answers(cx, &island, &hover(BLOCKS[0].0)).await;
        self.frame_after_input(cx).await?;
        let marks = self.evaluate(cx, &island, MARKS).await;
        self.island_shot(cx, "markdown-block-notes").await?;
        steps.check(
            "each annotated block is framed with its number in the margin, on the page and clear of the block's grip",
            both && marks["onPage"] == true && marks["clear"] == true,
            json!({ "marks": marks }),
        );

        self.close_tab(cx, panel)?;
        match original {
            Some(bytes) => std::fs::write(&file, bytes)?,
            None => {
                let _ = std::fs::remove_file(&file);
            }
        }
        for name in [FILE, PAGE, "e2e-block-notes.svg"] {
            let _ = std::fs::remove_file(root.join(name));
        }
        cx.update(|cx| crate::status_counters::refresh(root.to_path_buf(), cx));
        Ok(())
    }

    /// Whether `script` came to answer true within ten seconds.
    async fn page_answers(&self, cx: &mut AsyncApp, island: &Entity<Island>, script: &str) -> bool {
        let started = std::time::Instant::now();
        while started.elapsed() < Duration::from_secs(10) {
            if self.evaluate(cx, island, script).await == Value::Bool(true) {
                return true;
            }
            self.real_time(cx, Duration::from_millis(150), "poll the page again")
                .await;
        }
        false
    }
}

/// The quote saved with the note whose words are `note`.
fn saved_quote(file: &Path, note: &str) -> Option<String> {
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(file).ok()?).ok()?;
    let comments = saved.as_array().or_else(|| saved["comments"].as_array())?;
    comments
        .iter()
        .find(|comment| comment["body"] == note)
        .and_then(|comment| comment["quote"].as_str())
        .map(str::to_string)
}

/// This file's registration as the e2e module `markdown_block_notes` (`registry.rs`).
pub(super) const MODULE: super::registry::Module = super::registry::Module {
    after: super::registry::After::Repair,
    rank: 82,
    needs: &[],
    setup: false,
    covers: &[
        "src/editor/markdown/engine/source-overlays.ts",
        "src/editor/markdown/engine/chrome/block-menu.tsx",
        "src/editor/markdown/engine/chrome/annotation-margin.tsx",
        "src/editor/comments/comment-marks.css",
        "gpui/islands/markdown/annotations.ts",
    ],
    run: |run, cx, steps, fixture| Box::pin(run.markdown_block_notes(cx, steps, &fixture.root)),
};
