//! Folding a Markdown list in the visual editor (`list-folds.ts` in the
//! engine, `editor_panel/list_folds.rs` keeping the folds), driven with
//! native events on the visual editor of a scratch file:
//!
//! - a press on an item's bullet folds it, hiding its nested list, the file's
//!   bytes as they were, and the fold is kept for the file;
//! - a press on a leaf item's bullet changes nothing;
//! - ⌘. folds the item holding the caret (its parent, from a leaf) and
//!   ⌘⇧. unfolds every item;
//! - with the caret in a folded item's text, ArrowDown steps over its hidden
//!   children onto the next visible item;
//! - the tab closed and the file opened again draws the item folded;
//! - the open file renamed in the file tree keeps its folds under the new
//!   name, and the item stays drawn folded.
//!
//! and zooming into an item (`list-zoom.ts`, kept in the same store), on a
//! second scratch file opened after another so there is a place to go back to:
//!
//! - hovering an item shows the focus icon 3 px before the fold ring of its
//!   bullet (no drag grip: the bullet drags the item), and pressing it zooms into the item: its text becomes the
//!   title under breadcrumbs, the rest of the file is not drawn, the file's
//!   bytes stay as they were and the zoom is kept for the file;
//! - ⌘[ while zoomed zooms out and is the page's, ⌘[ with no zoom goes back
//!   to the file shown before, and ⌘] with the caret in an item zooms into it;
//! - the tab closed and the file opened again is zoomed into the same item.

#![cfg(target_os = "macos")]

use std::{path::Path, time::Duration};

use anyhow::Result;
use gpui::{AsyncApp, Entity, Pixels, Point};
use lattice_webview::Island;
use serde_json::{Value, json};

use super::{Run, Steps};
use crate::{
    editor_panel::{EditorPanel, list_folds},
    native,
};

const FILE: &str = "e2e-outline.md";

const ZOOM_FILE: &str = "e2e-zoom.md";

const ZOOM_OUTLINE: &str = "- Alpha
  - Alpha one
    - Deep
  - Alpha two
- Beta
  - Beta one
";

const OUTLINE: &str = "# Outline

- Parent
  - Child one
  - Child two
- Leaf
- Second
  - Nested
";

/// The page's view of the top-level item at `index`: its fold state, the
/// height of its nested list (0 when hidden), the point on its bullet and
/// one inside its text (both brought into view first).
fn item_facts(index: usize) -> String {
    format!(
        "(() => {{ const item = document.querySelectorAll('.lx-md-surface > ul > li')[{index}]; if (!item) return null; \
         item.scrollIntoView({{ block: 'center' }}); const r = item.getBoundingClientRect(); \
         const style = getComputedStyle(item); const size = parseFloat(style.fontSize); \
         const line = parseFloat(style.lineHeight) || size * 1.6; const dot = getComputedStyle(item, '::after'); \
         const text = item.querySelector(':scope > p, :scope > div > p') ?? item; const t = text.getBoundingClientRect(); \
         const nested = item.querySelector(':scope > ul, :scope > div > ul'); \
         return JSON.stringify({{ state: item.getAttribute('data-lx-fold'), expanded: item.getAttribute('aria-expanded'), \
           nested: nested ? nested.getBoundingClientRect().height : null, \
           bullet: [r.left + parseFloat(dot.left) + parseFloat(dot.width) / 2, r.top + line / 2], text: [t.left + 12, t.top + line / 2] }}); }})()"
    )
}

fn to_window(bounds: gpui::Bounds<Pixels>, xy: &Value) -> Option<Point<Pixels>> {
    let x = xy.get(0)?.as_f64()?;
    let y = xy.get(1)?.as_f64()?;
    Some(bounds.origin + gpui::point(gpui::px(x as f32), gpui::px(y as f32)))
}

impl Run {
    pub(super) async fn markdown_outline(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
    ) -> Result<()> {
        let _front = self.foreground(cx, "markdown outline folds").await?;
        let path = root.join(FILE);
        std::fs::write(&path, OUTLINE)?;
        let panel = self.open(cx, &path, None)?;
        let Some(island) = self.outline_island(cx, &panel).await else {
            steps.check(
                "a Markdown list item's bullet pressed folds the item",
                false,
                json!({ "drawn": false }),
            );
            return Ok(());
        };
        let native = self.native(cx)?;
        // A press on the bullet of "Parent".
        let parent = self.item_state(cx, &island, 0).await;
        let bounds = cx.update(|cx| island.read(cx).bounds(cx));
        if let Some(point) = bounds.and_then(|bounds| to_window(bounds, &parent["bullet"])) {
            native::send_mouse(native, native::Mouse::Moved, point)?;
            self.pause(cx, Duration::from_millis(100)).await;
            native::send_mouse(native, native::Mouse::Down, point)?;
            // The fold happens on release: a bullet also drags its item.
            self.pause(cx, Duration::from_millis(50)).await;
            native::send_mouse(native, native::Mouse::Up, point)?;
        }
        self.wait_for(cx, Duration::from_secs(3), |_, _| {
            list_folds::page_folds(root, FILE)
                .as_array()
                .is_some_and(|folds| !folds.is_empty())
        })
        .await;
        let folded = self.item_state(cx, &island, 0).await;
        let saved = list_folds::page_folds(root, FILE);
        let unchanged = std::fs::read_to_string(&path).is_ok_and(|text| text == OUTLINE);
        steps.check(
            "a Markdown list item's bullet pressed folds the item, hiding its nested list; the fold is kept for the file and the file's bytes stay as they were",
            parent["state"] == "open"
                && folded["state"] == "folded"
                && folded["expanded"] == "false"
                && folded["nested"].as_f64().is_none_or(|height| height < 1.)
                && saved.as_array().is_some_and(|folds| folds.len() == 1 && folds[0]["text"] == "Parent")
                && unchanged,
            json!({ "before": parent, "after": folded, "saved": saved, "unchanged": unchanged }),
        );

        // A press on a leaf's bullet.
        let leaf = self.item_state(cx, &island, 1).await;
        if let Some(point) = bounds.and_then(|bounds| to_window(bounds, &leaf["bullet"])) {
            native::send_mouse(native, native::Mouse::Down, point)?;
            native::send_mouse(native, native::Mouse::Up, point)?;
        }
        self.pause(cx, Duration::from_millis(300)).await;
        let leaf_after = self.item_state(cx, &island, 1).await;
        let saved = list_folds::page_folds(root, FILE);
        steps.check(
            "a Markdown list item without children has nothing to fold: its bullet pressed changes no fold",
            leaf["state"].is_null()
                && leaf_after["state"].is_null()
                && saved.as_array().is_some_and(|folds| folds.len() == 1),
            json!({ "before": leaf, "after": leaf_after, "saved": saved }),
        );

        // ⌘. at the caret in "Second", then ⌘⇧. unfolding all.
        let second = self.item_state(cx, &island, 2).await;
        if let Some(point) = bounds.and_then(|bounds| to_window(bounds, &second["text"])) {
            native::send_mouse(native, native::Mouse::Down, point)?;
            native::send_mouse(native, native::Mouse::Up, point)?;
        }
        self.pause(cx, Duration::from_millis(200)).await;
        native::send_chord(native, '.', true, false, false)?;
        self.pause(cx, Duration::from_millis(400)).await;
        let second_folded = self.item_state(cx, &island, 2).await;
        steps.check(
            "⌘. folds the Markdown list item holding the caret",
            second["state"] == "open" && second_folded["state"] == "folded",
            json!({ "before": second, "after": second_folded }),
        );
        native::send_chord(native, '.', true, false, true)?;
        self.pause(cx, Duration::from_millis(400)).await;
        let (first_open, second_open) = (
            self.item_state(cx, &island, 0).await,
            self.item_state(cx, &island, 2).await,
        );
        steps.check(
            "⌘⇧. unfolds every folded item when all of them with children are folded",
            first_open["state"] == "open" && second_open["state"] == "open",
            json!({ "first": first_open, "second": second_open }),
        );

        // Fold again and reopen the file: the fold is drawn again.
        if let Some(point) = bounds.and_then(|bounds| to_window(bounds, &first_open["bullet"])) {
            native::send_mouse(native, native::Mouse::Down, point)?;
            native::send_mouse(native, native::Mouse::Up, point)?;
        }
        self.wait_for(cx, Duration::from_secs(3), |_, _| {
            list_folds::page_folds(root, FILE)
                .as_array()
                .is_some_and(|folds| folds.len() == 1 && folds[0]["text"] == "Parent")
        })
        .await;

        // The caret in the folded item's text, then ArrowDown: it steps over the hidden children onto the next
        // visible item. (Sent to the page as a key event, which its handler reads as the window's would be.)
        let folded_parent = self.item_state(cx, &island, 0).await;
        if let Some(point) = bounds.and_then(|bounds| to_window(bounds, &folded_parent["text"])) {
            native::send_mouse(native, native::Mouse::Down, point)?;
            native::send_mouse(native, native::Mouse::Up, point)?;
        }
        self.pause(cx, Duration::from_millis(200)).await;
        let stepped = self
            .evaluate(
                cx,
                &island,
                "(() => { const surface = document.querySelector('.lx-md-surface'); \
                 surface.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowDown', bubbles: true, cancelable: true })); \
                 const at = getSelection()?.anchorNode; \
                 return (at?.nodeType === 1 ? at : at?.parentElement)?.closest('li')?.textContent?.trim().slice(0, 4) ?? null; })()",
            )
            .await;
        steps.check(
            "ArrowDown from a folded Markdown list item steps over its hidden children onto the next visible item",
            stepped == "Leaf",
            json!({ "caret in": stepped }),
        );

        // Closing the tab and opening the file again reads the folds back from the store the app writes to disk;
        // a relaunch is out of reach of this scenario, and reads the same file.
        self.close_tab(cx, panel)?;
        self.pause(cx, Duration::from_millis(300)).await;
        let panel = self.open(cx, &path, None)?;
        let reopened = match self.outline_island(cx, &panel).await {
            Some(island) => Some(self.item_state(cx, &island, 0).await),
            None => None,
        };
        steps.check(
            "a Markdown file closed and opened again draws the folded list item folded",
            reopened
                .as_ref()
                .is_some_and(|facts| facts["state"] == "folded"),
            json!({ "reopened": reopened, "saved": list_folds::page_folds(root, FILE) }),
        );
        // The open file renamed in the file tree: its folds follow it to the new path, and the item stays folded.
        const RENAMED: &str = "e2e-outline-renamed.md";
        if let Some(project) = cx.update(|cx| self.shell.read(cx).project().cloned()) {
            cx.update(|cx| project.update(cx, |project, cx| project.rescan(cx)));
        }
        self.pause(cx, Duration::from_millis(500)).await;
        let tree = cx.update(|cx| self.shell.read(cx).file_tree().clone());
        self.with_window(cx, |_, window, cx| {
            tree.update(cx, |tree, cx| tree.begin_rename(FILE.into(), window, cx))
        })?;
        self.pause(cx, Duration::from_millis(200)).await;
        self.with_window(cx, |_, window, cx| {
            tree.update(cx, |tree, cx| tree.confirm_name(RENAMED, window, cx))
        })?;
        let renamed = root.join(RENAMED);
        self.wait_for(cx, Duration::from_secs(8), |_, _| {
            renamed.is_file() && !path.exists()
        })
        .await;
        self.pause(cx, Duration::from_millis(500)).await;
        let (old, new) = (
            list_folds::page_folds(root, FILE),
            list_folds::page_folds(root, RENAMED),
        );
        let drawn = match self.outline_island(cx, &panel).await {
            Some(island) => Some(self.item_state(cx, &island, 0).await),
            None => None,
        };
        steps.check(
            "a renamed Markdown file's folds follow it to its new path and the item stays folded",
            old.as_array().is_some_and(Vec::is_empty)
                && new
                    .as_array()
                    .is_some_and(|folds| folds.len() == 1 && folds[0]["text"] == "Parent")
                && drawn
                    .as_ref()
                    .is_some_and(|facts| facts["state"] == "folded"),
            json!({ "old": old, "new": new, "drawn": drawn }),
        );
        self.close_tab(cx, panel)?;
        Ok(())
    }

    /// Zooming into a list item with the focus icon and ⌘] / ⌘[ (see the module's notes).
    pub(super) async fn markdown_outline_zoom(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
    ) -> Result<()> {
        let _front = self.foreground(cx, "markdown outline zoom").await?;
        // A file shown first, so that ⌘[ with nothing zoomed has somewhere to go back to.
        let earlier = root.join("e2e-outline-renamed.md");
        let path = root.join(ZOOM_FILE);
        std::fs::write(&path, ZOOM_OUTLINE)?;
        let first = if earlier.is_file() {
            Some(self.open(cx, &earlier, None)?)
        } else {
            None
        };
        self.pause(cx, Duration::from_millis(500)).await;
        let panel = self.open(cx, &path, None)?;
        let Some(island) = self.zoom_island(cx, &panel).await else {
            steps.check(
                "hovering a Markdown list item shows a focus icon that zooms into it",
                false,
                json!({ "drawn": false }),
            );
            return Ok(());
        };
        let native = self.native(cx)?;
        let bounds = cx.update(|cx| island.read(cx).bounds(cx));
        self.zoom_shot(cx, "zoom-before").await?;

        // Hover the first item's text: the focus icon appears 3 px before its bullet's fold ring.
        // The ring is not drawn on a hovered text, so its left edge is read from the dot: 3 px clear and a 1 px line (lattice-visual-editor.css).
        let facts = self.item_state(cx, &island, 0).await;
        if let Some(point) = bounds.and_then(|bounds| to_window(bounds, &facts["text"])) {
            native::send_mouse(native, native::Mouse::Moved, point)?;
        }
        self.pause(cx, Duration::from_millis(400)).await;
        let icon = self
            .evaluate(
                cx,
                &island,
                "(() => { const icon = document.querySelector('.lx-md-zoom-focus'); if (!icon) return null; \
                 const item = document.querySelectorAll('.lx-md-surface > ul > li')[0]; const dot = getComputedStyle(item, '::after'); \
                 const i = icon.querySelector('svg').getBoundingClientRect(); const r = item.getBoundingClientRect(); \
                 const grip = document.querySelector('.lx-md-block-control.is-grip')?.querySelector('svg')?.getBoundingClientRect(); \
                 const ringLeft = r.left + parseFloat(dot.left) - 3 - 1; \
                 return JSON.stringify({ width: i.width, gap: ringLeft - i.right, clear: grip ? i.left - grip.right : null, \
                   title: icon.title, at: [i.left + i.width / 2, i.top + i.height / 2] }); })()",
            )
            .await;
        let icon: Value = icon
            .as_str()
            .and_then(|text| serde_json::from_str(text).ok())
            .unwrap_or(Value::Null);
        steps.check(
            "hovering a Markdown list item shows a 14 px focus icon 3 px before its bullet's fold ring, with the list's own grip to its left and not overlapping it, titled with its key",
            icon["width"].as_f64().is_some_and(|width| (width - 14.).abs() < 0.6)
                && icon["gap"].as_f64().is_some_and(|gap| (gap - 3.).abs() < 1.5)
                && icon["clear"].as_f64().is_some_and(|clear| (2.0..10.0).contains(&clear))
                && icon["title"].as_str().is_some_and(|title| title.contains('⌘')),
            json!({ "icon": icon }),
        );

        // Pressing the icon zooms into the item.
        if let Some(point) = bounds.and_then(|bounds| to_window(bounds, &icon["at"])) {
            native::send_mouse(native, native::Mouse::Moved, point)?;
            native::send_mouse(native, native::Mouse::Down, point)?;
            native::send_mouse(native, native::Mouse::Up, point)?;
        }
        self.wait_for(cx, Duration::from_secs(3), |_, _| {
            list_folds::page_zoom(root, ZOOM_FILE).is_object()
        })
        .await;
        let zoomed = self
            .evaluate(
                cx,
                &island,
                "(() => { const root = document.querySelector('.lx-zoom-root'); \
                 const title = root?.querySelector(':scope > p'); \
                 const crumbs = Array.from(document.querySelectorAll('.lx-md-zoom-crumbs .lx-md-zoom-crumb')).map((c) => c.textContent); \
                 const hidden = Array.from(document.querySelectorAll('.lx-md-surface > ul > li')).filter((li) => li.getBoundingClientRect().height === 0 && li.classList.contains('lx-zoom-hidden')).length; \
                 return JSON.stringify({ title: title?.textContent ?? null, titleSize: title ? parseFloat(getComputedStyle(title).fontSize) : null, \
                   body: parseFloat(getComputedStyle(document.querySelector('.lx-md-surface')).fontSize), crumbs, hidden, \
                   rail: !!document.querySelector('.visual-heading-rail') && getComputedStyle(document.querySelector('.visual-heading-rail')).display !== 'none' }); })()",
            )
            .await;
        let zoomed: Value = zoomed
            .as_str()
            .and_then(|text| serde_json::from_str(text).ok())
            .unwrap_or(Value::Null);
        let saved = list_folds::page_zoom(root, ZOOM_FILE);
        let unchanged = std::fs::read_to_string(&path).is_ok_and(|text| text == ZOOM_OUTLINE);
        steps.check(
            "pressing the focus icon zooms into the item: its text is the title under breadcrumbs, the rest of the file is not drawn, the zoom is kept for the file and the file's bytes stay as they were",
            zoomed["title"] == "Alpha"
                && zoomed["titleSize"].as_f64().zip(zoomed["body"].as_f64()).is_some_and(|(title, body)| title > body * 1.3)
                && zoomed["crumbs"].as_array().is_some_and(|crumbs| crumbs.len() == 2 && crumbs[1] == "Alpha")
                && zoomed["hidden"] == 1
                && saved["text"] == "Alpha"
                && unchanged,
            json!({ "zoomed": zoomed, "saved": saved, "unchanged": unchanged }),
        );

        self.zoom_shot(cx, "zoom-after").await?;

        // A press on the empty page below the zoomed item's last child starts a new empty child there.
        let before = self
            .evaluate(
                cx,
                &island,
                "document.querySelectorAll('.lx-zoom-root > ul > li').length",
            )
            .await;
        let blank = self
            .evaluate(
                cx,
                &island,
                "(() => { const r = document.querySelector('.lx-md-surface').getBoundingClientRect(); \
                 const last = document.querySelector('.lx-zoom-root').getBoundingClientRect(); \
                 return JSON.stringify({ at: [r.left + r.width / 2, Math.min(r.bottom - 10, last.bottom + 120)] }); })()",
            )
            .await;
        let blank: Value = blank
            .as_str()
            .and_then(|text| serde_json::from_str(text).ok())
            .unwrap_or(Value::Null);
        if let Some(point) = bounds.and_then(|bounds| to_window(bounds, &blank["at"])) {
            native::send_mouse(native, native::Mouse::Moved, point)?;
            native::send_mouse(native, native::Mouse::Down, point)?;
            native::send_mouse(native, native::Mouse::Up, point)?;
        }
        self.pause(cx, Duration::from_millis(400)).await;
        let after = self
            .evaluate(
                cx,
                &island,
                "(() => { const items = document.querySelectorAll('.lx-zoom-root > ul > li'); const caret = getSelection().anchorNode; \
                 const row = caret && (caret.nodeType === 1 ? caret : caret.parentElement)?.closest('li'); \
                 return JSON.stringify({ items: items.length, last: items[items.length - 1]?.textContent ?? null, caretInLast: !!row && row === items[items.length - 1] }); })()",
            )
            .await;
        let after: Value = after
            .as_str()
            .and_then(|text| serde_json::from_str(text).ok())
            .unwrap_or(Value::Null);
        steps.check(
            "pressing the empty page below a zoomed item's last child starts a new empty child with the caret in it",
            before.as_u64().is_some_and(|before| after["items"] == before + 1)
                && after["last"] == ""
                && after["caretInLast"] == true,
            json!({ "before": before, "after": after, "at": blank["at"] }),
        );

        // The tab closed and the file opened again: zoomed into the same item.
        self.close_tab(cx, panel)?;
        self.pause(cx, Duration::from_millis(300)).await;
        let panel = self.open(cx, &path, None)?;
        let reopened = match self.zoom_island(cx, &panel).await {
            Some(island) => Some(
                self.evaluate(
                    cx,
                    &island,
                    "document.querySelector('.lx-zoom-root > p')?.textContent ?? null",
                )
                .await,
            ),
            None => None,
        };
        steps.check(
            "a Markdown file closed and opened again is zoomed into the same list item",
            reopened.as_ref().is_some_and(|title| *title == "Alpha"),
            json!({ "reopened": reopened, "saved": list_folds::page_zoom(root, ZOOM_FILE) }),
        );

        // ⌘[ while zoomed zooms out, and stays in the file.
        if let Some(island) = self.zoom_island(cx, &panel).await {
            native::send_chord(native, '[', true, false, false)?;
            self.pause(cx, Duration::from_millis(500)).await;
            let out = self.evaluate(cx, &island, "document.querySelector('.lx-zoom-root') === null && document.querySelectorAll('.lx-md-surface > ul > li').length").await;
            let front = cx.update(|cx| self.shell.read(cx).active_editor_path(cx));
            steps.check(
                "⌘[ while zoomed zooms out one level and the file stays the front one",
                out == 2 && front.as_deref().is_some_and(|name| name.ends_with(ZOOM_FILE)) && list_folds::page_zoom(root, ZOOM_FILE).is_null(),
                json!({ "visible items": out, "front": front, "saved": list_folds::page_zoom(root, ZOOM_FILE) }),
            );
            // ⌘[ with nothing zoomed is the app's Back: to the file shown before.
            if first.is_some() {
                native::send_chord(native, '[', true, false, false)?;
                self.pause(cx, Duration::from_millis(800)).await;
                let back = cx.update(|cx| self.shell.read(cx).active_editor_path(cx));
                steps.check(
                    "⌘[ with no zoom is still the app's Back",
                    back.as_deref()
                        .is_some_and(|name| name.ends_with("e2e-outline-renamed.md")),
                    json!({ "front": back }),
                );
            }
        }
        // ⌘] with the caret in an item zooms into it.
        let panel = self.open(cx, &path, None)?;
        if let Some(island) = self.zoom_island(cx, &panel).await {
            let beta = self.item_state(cx, &island, 1).await;
            let bounds = cx.update(|cx| island.read(cx).bounds(cx));
            if let Some(point) = bounds.and_then(|bounds| to_window(bounds, &beta["text"])) {
                native::send_mouse(native, native::Mouse::Down, point)?;
                native::send_mouse(native, native::Mouse::Up, point)?;
            }
            self.pause(cx, Duration::from_millis(200)).await;
            native::send_chord(native, ']', true, false, false)?;
            self.pause(cx, Duration::from_millis(500)).await;
            let title = self
                .evaluate(
                    cx,
                    &island,
                    "document.querySelector('.lx-zoom-root > p')?.textContent ?? null",
                )
                .await;
            steps.check(
                "⌘] with the caret in a Markdown list item zooms into it",
                title == "Beta" && list_folds::page_zoom(root, ZOOM_FILE)["text"] == "Beta",
                json!({ "title": title, "saved": list_folds::page_zoom(root, ZOOM_FILE) }),
            );
            native::send_chord(native, '[', true, false, false)?;
            self.pause(cx, Duration::from_millis(300)).await;
        }
        self.close_tab(cx, panel)?;
        Ok(())
    }

    /// The window as composited, into `LATTICE_E2E_SHOTS` when it names a folder (the change's Before and After pictures).
    async fn zoom_shot(&self, cx: &mut AsyncApp, name: &str) -> Result<()> {
        let Some(dir) = std::env::var_os("LATTICE_E2E_SHOTS") else {
            return Ok(());
        };
        let number = native::window_number(self.native(cx)?);
        native::order_front(self.native(cx)?);
        self.pause(cx, Duration::from_millis(600)).await;
        let _ = std::process::Command::new("screencapture")
            .args(["-x", "-o", &format!("-l{number}")])
            .arg(Path::new(&dir).join(format!("{name}.png")))
            .status();
        Ok(())
    }

    /// The zoom file's visual editor once drawn with its two top-level items.
    async fn zoom_island(
        &self,
        cx: &mut AsyncApp,
        panel: &Entity<EditorPanel>,
    ) -> Option<Entity<Island>> {
        let drawn = self
            .wait_for(cx, Duration::from_secs(40), |_, cx| {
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
        })?;
        if !drawn {
            return None;
        }
        let started = std::time::Instant::now();
        while started.elapsed() < Duration::from_secs(10) {
            let count = self
                .evaluate(
                    cx,
                    &island,
                    "document.querySelectorAll('.lx-md-surface > ul > li').length",
                )
                .await;
            // A zoomed page keeps its top-level items in the document, so the count is the file's.
            if count == 2 {
                return Some(island);
            }
            self.pause(cx, Duration::from_millis(150)).await;
        }
        None
    }

    /// The top-level item `index`'s facts once two reads a quarter second
    /// apart agree (an animation or a pane still resizing moves its bullet).
    async fn item_state(&self, cx: &mut AsyncApp, island: &Entity<Island>, index: usize) -> Value {
        let script = item_facts(index);
        let mut last = self.evaluate(cx, island, &script).await;
        for _ in 0..10 {
            self.pause(cx, Duration::from_millis(250)).await;
            let next = self.evaluate(cx, island, &script).await;
            if next == last {
                break;
            }
            last = next;
        }
        last
    }

    /// The file's visual editor once drawn, with its lists.
    async fn outline_island(
        &self,
        cx: &mut AsyncApp,
        panel: &Entity<EditorPanel>,
    ) -> Option<Entity<Island>> {
        let drawn = self
            .wait_for(cx, Duration::from_secs(40), |_, cx| {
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
        })?;
        if !drawn {
            return None;
        }
        let started = std::time::Instant::now();
        while started.elapsed() < Duration::from_secs(10) {
            let count = self
                .evaluate(
                    cx,
                    &island,
                    "document.querySelectorAll('.lx-md-surface > ul > li').length",
                )
                .await;
            if count == 3 {
                return Some(island);
            }
            self.pause(cx, Duration::from_millis(150)).await;
        }
        None
    }
}

/// This file's registration as the e2e module `markdown_outline` (`registry.rs`).
pub(super) const MODULE: super::registry::Module = super::registry::Module {
    after: super::registry::After::Repair,
    rank: 83,
    needs: &[],
    setup: false,
    covers: &[
        "gpui/crates/lattice-gpui/src/editor_panel/list_folds.rs",
        "src/editor/markdown/engine/list-folds.ts",
        "src/editor/markdown/engine/list-zoom.ts",
    ],
    run: |run, cx, steps, fixture| {
        Box::pin(async move {
            run.markdown_outline(cx, steps, &fixture.root).await?;
            run.markdown_outline_zoom(cx, steps, &fixture.root).await
        })
    },
};
