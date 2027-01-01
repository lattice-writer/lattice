//! A note on a whole block of a Markdown page (`source-overlays.ts`,
//! `chrome/block-menu.tsx` in the engine): a picture and an HTML page, each
//! chosen by its grip, annotated from the first item of the grip's menu and
//! saved into `.research/annotations.json`; then framed whole, its pin in
//! the margin, and the number clear of the block's grip.
//!
//! Then what the writer asks the agent about them: Save alone sends nothing;
//! Save and revise now, and Revise from annotations, open the Agent panel and
//! send its page the blocks' numbers, while a note on text is still asked as
//! a text task and waits as a proposal. A stand-in answers for the Agent: it
//! reads the note with the panel's own annotation tool and edits the page the
//! block shows, which the Markdown page then draws.
//!
//! The page is driven by events of its own document: the menu and the form
//! are drawn by the page, where the app's native pointer adds nothing.

#![cfg(target_os = "macos")]

use std::{path::Path, time::Duration};

use anyhow::Result;
use gpui::{AsyncApp, Entity};
use lattice_core::project;
use lattice_webview::Island;
use serde_json::{Value, json};

use super::{Run, Steps};
use crate::annotations::{model, store};

/// The agent's answer about the text note.
const REPLY: &str = "<revision>The very end.</revision>\n<reason>Clearer.</reason>";

/// Keeps what the window asks the Agent's composer for.
const LISTEN: &str = "(() => { if (!window.latticeHost) return false; \
     if (!window.__e2eAsks) { window.__e2eAsks = []; \
       window.latticeHost.on('agent:deck-request', (p) => window.__e2eAsks.push(p)); } \
     window.__e2eAsks.length = 0; return true; })()";

const HEARD: &str = "JSON.stringify(window.__e2eAsks || [])";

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

/// Writes `note` into the open form and saves it, with ⌘↵ or, to revise at
/// once, ⇧⌘↵; false until the form is there.
fn write_note(note: &str, revise: bool) -> String {
    format!(
        "(() => {{ const field = document.querySelector('.lx-md-comment-composer textarea'); if (!field) return false; \
         Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value').set.call(field, '{note}'); \
         field.dispatchEvent(new Event('input', {{ bubbles: true }})); \
         setTimeout(() => field.dispatchEvent(new KeyboardEvent('keydown', {{ key: 'Enter', code: 'Enter', metaKey: true, shiftKey: {revise}, bubbles: true, cancelable: true }})), 0); \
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

        let surface = cx.update(|cx| self.shell.read(cx).agent.panel.read(cx).surface().clone());
        self.with_window(cx, |shell, window, cx| {
            shell.update(cx, |shell, cx| shell.show_view("agent", true, window, cx))
        })?;
        self.wait_for(cx, Duration::from_secs(20), |_, cx| {
            surface.read(cx).is_drawn()
        })
        .await;
        let Some(agent) = cx.update(|cx| surface.read(cx).island().cloned()) else {
            steps.check(
                "the Agent panel hosts the Agent island",
                false,
                json!({ "reason": "no island: the island pages are not built" }),
            );
            return Ok(());
        };
        let listening = self.page_answers(cx, &agent, LISTEN).await;
        cx.update(|cx| {
            self.shell
                .update(cx, |shell, cx| shell.hide_view("agent", cx))
        });
        let rounds_dir = root.join(".research/annotation-rounds");
        let rounds_existed = rounds_dir.exists();

        // The picture's note is only saved; the page's is revised at once.
        for ((selector, note, quote), revise) in BLOCKS.into_iter().zip([false, true]) {
            let hovered = self.page_answers(cx, &island, &hover(selector)).await;
            let pressed = self.page_answers(cx, &island, PRESS_GRIP).await;
            self.page_answers(cx, &island, &format!("!!({FIRST_ITEM})"))
                .await;
            let first = self.evaluate(cx, &island, FIRST_ITEM).await;
            let chosen = self.page_answers(cx, &island, CHOOSE_FIRST).await;
            let written = self
                .page_answers(cx, &island, &write_note(note, revise))
                .await;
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
            if !revise {
                self.real_time(cx, Duration::from_secs(1), "Save must send nothing")
                    .await;
                let heard = self.evaluate(cx, &agent, HEARD).await;
                let shown = cx.update(|cx| surface.read(cx).is_shown());
                steps.check(
                    "saving a note on a picture asks the Agent nothing",
                    listening && heard == json!([]) && !shown,
                    json!({ "listening": listening, "heard": heard, "shown": shown }),
                );
            }
        }
        let numbers: Vec<u32> = BLOCKS
            .iter()
            .filter_map(|(_, note, _)| number_of(root, note))
            .collect();
        let at_once = self
            .page_answers(
                cx,
                &agent,
                &asked_last(numbers.get(1..).unwrap_or_default()),
            )
            .await;
        let shown = cx.update(|cx| surface.read(cx).is_shown());
        steps.check(
            "Save and revise now on an HTML block opens the Agent panel and sends it that note's number",
            numbers.len() == 2 && at_once && shown,
            json!({ "numbers": numbers, "heard": self.evaluate(cx, &agent, HEARD).await, "shown": shown }),
        );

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

        // Revise from annotations: the blocks go to the panel together, the
        // text note to a text task, whose proposal waits for the writer.
        let text_note = cx.update(|cx| {
            let start = NOTES.find("The end.")?;
            let author = store::author(root, cx);
            let note = model::new_note(
                FILE,
                NOTES,
                start,
                start + "The end.".len(),
                "Say which end",
                None,
                &author,
            )?;
            store::store(cx).update(cx, |store, cx| store.add(root, note, cx))
        });
        self.with_window(cx, |shell, _, cx| {
            shell.update(cx, |shell, cx| {
                shell.sync_rounds(cx);
                shell.annotation_rounds().update(cx, |rounds, cx| {
                    rounds.script_reply(Some(REPLY.into()));
                    rounds.revise(None, cx)
                })
            })
        })?;
        let together = self.page_answers(cx, &agent, &asked_last(&numbers)).await;
        let proposed = self
            .wait_for(cx, Duration::from_secs(10), |_, _| {
                project::read_annotations(root).is_ok_and(|read| {
                    read.annotations.iter().any(|note| {
                        Some(&note.id) == text_note.as_ref()
                            && note
                                .revision
                                .as_ref()
                                .is_some_and(|revision| revision.state == "proposed")
                    })
                })
            })
            .await;
        steps.check(
            "Revise from annotations sends the blocks' notes to the panel and leaves the text note a proposal to accept or reject",
            together && proposed,
            json!({ "heard": self.evaluate(cx, &agent, HEARD).await, "proposed": proposed }),
        );

        // The stand-in Agent: the note names the file, which it edits.
        let read = self
            .agent_call(
                cx,
                &agent,
                "window.__TAURI_INTERNALS__.invoke('list_annotations')",
                Duration::from_secs(10),
            )
            .await;
        let names_page = read["ok"]["annotations"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|note| {
                note["number"].as_u64() == numbers.get(1).map(|number| u64::from(*number))
                    && note["quote"]
                        .as_str()
                        .is_some_and(|quote| quote.contains(PAGE))
            });
        std::fs::write(root.join(PAGE), "<!doctype html><p>LargerLabels</p>")?;
        let drawn = self
            .page_answers(
                cx,
                &island,
                "[...document.querySelectorAll('iframe.lx-md-html-frame')].some((frame) => frame.srcdoc.includes('LargerLabels'))",
            )
            .await;
        steps.check(
            "a stand-in Agent reads the note and edits the page its block shows, which the Markdown page draws",
            names_page && drawn,
            json!({ "read": read, "drawn": drawn }),
        );

        cx.update(|cx| {
            let rounds = self.shell.read(cx).annotation_rounds();
            rounds.update(cx, |rounds, cx| {
                rounds.script_reply(None);
                rounds.close_review(cx);
            });
            self.shell
                .update(cx, |shell, cx| shell.hide_view("agent", cx));
        });
        if !rounds_existed {
            let _ = std::fs::remove_dir_all(&rounds_dir);
        }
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

/// Whether the last request for the composer names exactly `numbers`.
fn asked_last(numbers: &[u32]) -> String {
    let numbers = json!(numbers);
    format!(
        "(() => {{ const last = (window.__e2eAsks || []).at(-1); \
         return last?.kind === 'revise-annotations' && JSON.stringify(last.annotations) === '{numbers}'; }})()"
    )
}

/// The number of the note whose words are `note`.
fn number_of(root: &Path, note: &str) -> Option<u32> {
    let read = project::read_annotations(root).ok()?;
    read.annotations
        .iter()
        .find(|comment| comment.body == note)
        .map(|comment| comment.number)
}

/// The quote saved with the note whose words are `note`.
fn saved_quote(file: &Path, note: &str) -> Option<String> {
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(file).ok()?).ok()?;
    let comments = saved
        .as_array()
        .or_else(|| saved["annotations"].as_array())?;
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
        "gpui/crates/lattice-gpui/src/annotations/rounds/panel_handoff.rs",
        "src/agent/agent-composer-requests.ts",
    ],
    run: |run, cx, steps, fixture| Box::pin(run.markdown_block_notes(cx, steps, &fixture.root)),
};
