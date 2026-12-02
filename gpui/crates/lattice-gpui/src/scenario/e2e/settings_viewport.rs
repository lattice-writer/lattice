//! Synara's Settings selects in the GPUI island, against a real Synara
//! service in a real WKWebView (#1384): the frame is as tall as its page and
//! the island's sheet scrolls it, so only the host can tell the page which
//! part of the frame is in view. The pane posts it
//! (`lattice:settings-viewport`, `visibleSynaraSettingsFrame` in
//! `synara-settings-pane.tsx`) and the fork's selects take it as their
//! collision boundary.
//!
//! In a window short enough to scroll the sheet, with a select of the
//! Providers page placed just above the sheet's bottom edge and then just
//! below its top edge:
//!
//! - the frame has heard the viewport message, and what it says is the part
//!   of the frame the sheet shows, as measured from the island's page;
//! - a native press opens the select's list, and the whole list is drawn
//!   inside the sheet, never past either edge; Escape closes it and leaves
//!   Settings open.
//!
//! The frame is cross-origin, so its document is read through the probe an
//! e2e run adds to every island subframe (`LATTICE_E2E_FRAME_PROBE`,
//! lattice-webview's `island/frame_probe.js`). It needs a staged Synara
//! runtime (`node scripts/prepare-synara-sidecar.mjs`, or
//! `LATTICE_GPUI_RESOURCES`); without one the page shows its loading surface
//! and the step says it was skipped. With `LATTICE_E2E_SHOTS=DIR` the window
//! is saved with each list open.

#![cfg(target_os = "macos")]

use std::time::Duration;

use anyhow::Result;
use gpui::{AsyncApp, Entity, point, px};
use lattice_settings::SettingsTab;
use serde_json::{Value, json};

use super::{super::Run, Steps};
use crate::native;

/// A height short enough that the Providers page scrolls in the sheet.
const SHORT_HEIGHT: f32 = 600.;
/// How far inside the sheet's edge the select is placed.
const EDGE_GAP: f64 = 12.;
/// Rounding between WebKit's layout and the page's rects, in CSS px.
const SLACK: f64 = 1.5;

/// The island page's sheet (the Settings scroll viewport) and the frame in
/// it, in the page's CSS px.
const GEOMETRY: &str = "(() => { \
     const viewport = document.querySelector('[data-slot=\"scroll-area-viewport\"]'); \
     const frame = viewport && viewport.querySelector('iframe'); \
     const rect = (element) => { const box = element.getBoundingClientRect(); \
       return { x: box.x, y: box.y, width: box.width, height: box.height }; }; \
     const loading = document.querySelector('.synara-loading-surface'); \
     return JSON.stringify({ \
       loading: !!loading, loadingText: loading ? loading.textContent.trim().slice(0, 200) : null, \
       sheet: viewport ? rect(viewport) : null, frame: frame ? rect(frame) : null, \
       frameShown: !!frame && getComputedStyle(frame).visibility !== 'hidden', \
       scrollTop: viewport ? viewport.scrollTop : 0, \
       maxScroll: viewport ? viewport.scrollHeight - viewport.clientHeight : 0, \
       innerHeight: window.innerHeight }); })()";

#[derive(Clone, Copy, Debug)]
struct Rect {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

impl Rect {
    fn read(value: &Value) -> Option<Self> {
        Some(Self {
            x: value.get("x")?.as_f64()?,
            y: value.get("y")?.as_f64()?,
            width: value.get("width")?.as_f64()?,
            height: value.get("height")?.as_f64()?,
        })
    }

    fn bottom(&self) -> f64 {
        self.y + self.height
    }
}

impl Run {
    /// Ask the Synara frame's probe what it draws, through the island page.
    async fn frame_probe(
        &self,
        cx: &mut AsyncApp,
        island: &Entity<lattice_webview::Island>,
    ) -> Value {
        let ask = format!(
            "(() => {{ window.__e2eFrameProbe ??= {{}}; \
             if (!window.__e2eFrameProbeListening) {{ window.__e2eFrameProbeListening = true; \
               window.addEventListener('message', (event) => {{ \
                 if (event.data?.type === 'lattice-e2e:frame-probe-result') \
                   window.__e2eFrameProbe[event.data.id] = event.data.result; }}); }} \
             const id = 'probe-' + Math.random().toString(36).slice(2); \
             const frame = document.querySelector('[data-slot=\"scroll-area-viewport\"] iframe'); \
             if (!frame || !frame.contentWindow) return JSON.stringify(null); \
             frame.contentWindow.postMessage({{ type: 'lattice-e2e:frame-probe', id }}, '*'); \
             return JSON.stringify(id); }})()"
        );
        let Some(id) = self
            .evaluate(cx, island, &ask)
            .await
            .as_str()
            .map(str::to_string)
        else {
            return Value::Null;
        };
        let read = format!("JSON.stringify(window.__e2eFrameProbe?.['{id}'] ?? null)");
        for _ in 0..40 {
            let answer = self.evaluate(cx, island, &read).await;
            if !answer.is_null() {
                return answer;
            }
            self.pause(cx, Duration::from_millis(50)).await;
        }
        Value::Null
    }

    /// The whole step, with the window's size and Settings put back after.
    pub(super) async fn settings_viewport(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
    ) -> Result<()> {
        let before = self.with_window(cx, |_, window, _| window.viewport_size())?;
        let result = self.settings_viewport_steps(cx, steps).await;
        cx.update(|cx| self.shell.update(cx, |shell, cx| shell.close_settings(cx)));
        self.pause(cx, Duration::from_millis(300)).await;
        self.resize_to(cx, f32::from(before.width), f32::from(before.height))
            .await?;
        if let Err(error) = result {
            steps.check(
                "Synara's Settings lists stay inside the scrolled sheet",
                false,
                json!({ "error": format!("{error:#}") }),
            );
        }
        Ok(())
    }

    async fn settings_viewport_steps(&self, cx: &mut AsyncApp, steps: &mut Steps) -> Result<()> {
        let width = self.with_window(cx, |_, window, _| f32::from(window.viewport_size().width))?;
        self.resize_to(cx, width, SHORT_HEIGHT).await?;
        self.with_window(cx, |shell, window, cx| {
            shell.update(cx, |shell, cx| {
                shell.open_settings(Some(SettingsTab::Agent), window, cx)
            })
        })?;

        // The service starts, the page loads and answers its section request;
        // a run without a staged runtime shows the loading surface and no frame.
        let mut island = None;
        let mut geometry = Value::Null;
        let mut probe = Value::Null;
        for _ in 0..240 {
            island = cx.update(|cx| {
                let dialog = self.shell.read(cx).settings.clone()?;
                dialog.read(cx).synara_island(cx)
            });
            if let Some(island) = &island {
                geometry = self.evaluate(cx, island, GEOMETRY).await;
                if geometry["frameShown"] == Value::Bool(true) {
                    probe = self.frame_probe(cx, island).await;
                    // The frame takes its page's height from the page's
                    // report, a moment after its selects draw.
                    if probe["triggers"]
                        .as_array()
                        .is_some_and(|list| !list.is_empty())
                        && geometry["maxScroll"].as_f64().is_some_and(|max| max > 0.)
                    {
                        self.pause(cx, Duration::from_millis(500)).await;
                        geometry = self.evaluate(cx, island, GEOMETRY).await;
                        probe = self.frame_probe(cx, island).await;
                        break;
                    }
                }
            }
            self.pause(cx, Duration::from_millis(250)).await;
        }
        let Some(island) = island else {
            steps.check(
                "Settings › Providers draws Synara's page in its island",
                false,
                json!({}),
            );
            return Ok(());
        };
        let runtime_staged = crate::structured::resources::agent_bundle()
            .join("synara-runtime/server/dist/index.mjs")
            .is_file();
        if !runtime_staged {
            steps.check(
                "Synara's Settings lists stay inside the scrolled sheet (skipped: no Synara runtime staged)",
                true,
                json!({ "skipped": true, "page": geometry }),
            );
            return Ok(());
        }
        let (Some(sheet), Some(triggers)) = (
            Rect::read(&geometry["sheet"]),
            probe["triggers"].as_array().cloned(),
        ) else {
            steps.check(
                "Settings › Providers shows Synara's page with its selects",
                false,
                json!({ "page": geometry, "frame": probe }),
            );
            return Ok(());
        };
        // The window itself may cut the sheet.
        let inner = geometry["innerHeight"].as_f64().unwrap_or(f64::MAX);
        let sheet_top = sheet.y.max(0.);
        let sheet_bottom = sheet.bottom().min(inner);
        let max_scroll = geometry["maxScroll"].as_f64().unwrap_or(0.);
        let scroll_top = geometry["scrollTop"].as_f64().unwrap_or(0.);
        let frame_at_zero = Rect::read(&geometry["frame"]).map_or(0., |frame| frame.y + scroll_top);

        // A select is placed at an edge by scrolling the sheet; for each edge,
        // the first one the sheet can scroll there.
        let placed = |trigger: &Value, bottom: bool| -> Option<f64> {
            let rect = Rect::read(trigger)?;
            let top_in_sheet = frame_at_zero + rect.y;
            let scroll = if bottom {
                top_in_sheet + rect.height - (sheet_bottom - EDGE_GAP)
            } else {
                top_in_sheet - (sheet_top + EDGE_GAP)
            };
            (scroll >= 0. && scroll <= max_scroll).then_some(scroll)
        };
        let mut looks = Vec::new();
        let mut all = true;
        let zoom = cx.update(|cx| island.read(cx).page_zoom());
        let Some(origin) = cx
            .update(|cx| island.read(cx).bounds(cx))
            .map(|bounds| bounds.origin)
        else {
            steps.check("Synara's Settings island is drawn", false, json!({}));
            return Ok(());
        };

        for (edge, bottom) in [("bottom", true), ("top", false)] {
            let Some((index, scroll)) = triggers
                .iter()
                .enumerate()
                .find_map(|(index, trigger)| placed(trigger, bottom).map(|scroll| (index, scroll)))
            else {
                all = false;
                looks.push(json!({
                    "edge": edge, "error": "no select can be scrolled to this edge",
                    "triggers": triggers, "sheet": geometry["sheet"], "max_scroll": max_scroll,
                }));
                continue;
            };
            self.evaluate(
                cx,
                &island,
                &format!(
                    "(() => {{ document.querySelector('[data-slot=\"scroll-area-viewport\"]').scrollTop = {scroll}; \
                     return JSON.stringify(true); }})()"
                ),
            )
            .await;
            // The scroll's frame, the pane's next animation frame and its message.
            self.pause(cx, Duration::from_millis(400)).await;
            let page = self.evaluate(cx, &island, GEOMETRY).await;
            let before_open = self.frame_probe(cx, &island).await;
            let (Some(frame), Some(trigger)) = (
                Rect::read(&page["frame"]),
                Rect::read(&before_open["triggers"][index]),
            ) else {
                all = false;
                looks.push(json!({ "edge": edge, "page": page, "frame": before_open }));
                continue;
            };

            // What the host should have told the frame: the part of it the
            // sheet shows, in the frame's own px.
            let visible_top = sheet_top.max(frame.y) - frame.y;
            let visible_bottom = sheet_bottom.min(frame.bottom()) - frame.y;
            let heard = &before_open["viewport"];
            let message_agrees = heard["top"]
                .as_f64()
                .is_some_and(|top| (top - visible_top).abs() <= SLACK)
                && heard["height"]
                    .as_f64()
                    .is_some_and(|height| (height - (visible_bottom - visible_top)).abs() <= SLACK);

            let center = point(
                origin.x + px(((frame.x + trigger.x + trigger.width / 2.) * zoom) as f32),
                origin.y + px(((frame.y + trigger.y + trigger.height / 2.) * zoom) as f32),
            );
            let (opened, after, settings_open) = {
                // A press on the page activates the app (`input_lock.rs`).
                let _front = self.foreground(cx, "Synara's Settings select").await?;
                let native = self.native(cx)?;
                native::send_mouse(native, native::Mouse::Moved, center)?;
                self.pause(cx, Duration::from_millis(150)).await;
                native::send_click(native, center)?;
                // The list's measurement and its opening motion.
                self.pause(cx, Duration::from_millis(700)).await;
                let opened = self.frame_probe(cx, &island).await;
                if let Some(dir) = std::env::var_os("LATTICE_E2E_SHOTS") {
                    // The screen's copy: the offscreen capture draws no webview.
                    std::fs::create_dir_all(&dir)?;
                    let out =
                        std::path::Path::new(&dir).join(format!("settings-viewport-{edge}.png"));
                    std::process::Command::new("screencapture")
                        .args(["-x", "-o", &format!("-l{}", native::window_number(native))])
                        .arg(&out)
                        .status()?;
                }
                // Escape closes the list and leaves Settings open.
                native::send_key(native, '\u{1b}', false)?;
                self.pause(cx, Duration::from_millis(500)).await;
                let after = self.frame_probe(cx, &island).await;
                let settings_open = cx.update(|cx| self.shell.read(cx).settings.is_some());
                (opened, after, settings_open)
            };
            let popup = Rect::read(&opened["popup"]).map(|popup| Rect {
                x: frame.x + popup.x,
                y: frame.y + popup.y,
                ..popup
            });
            let drawn = opened["popup"]["opacity"].as_str() == Some("1")
                && opened["popup"]["options"]
                    .as_u64()
                    .is_some_and(|count| count > 0);
            let inside = popup.is_some_and(|popup| {
                popup.height > 0.
                    && popup.y >= sheet_top - SLACK
                    && popup.bottom() <= sheet_bottom + SLACK
                    && popup.x >= sheet.x - SLACK
                    && popup.x + popup.width <= sheet.x + sheet.width + SLACK
            });

            let closed = !after.is_null() && after["popup"].is_null() && settings_open;
            let ok = message_agrees && drawn && inside && closed;
            all &= ok;
            looks.push(json!({
                "edge": edge, "ok": ok, "select": before_open["triggers"][index]["text"],
                "scroll": scroll, "sheet": [sheet_top, sheet_bottom],
                "frame": [frame.y, frame.bottom()],
                "expected_viewport": { "top": visible_top, "height": visible_bottom - visible_top },
                "heard_viewport": heard, "viewport_messages": before_open["viewportMessages"],
                "message_agrees": message_agrees,
                "popup_in_page": popup.map(|popup| [popup.y, popup.bottom()]),
                "popup": opened["popup"], "drawn": drawn, "inside": inside,
                "closed": closed, "settings_open": settings_open,
            }));
        }
        steps.check(
            "Synara's Settings lists open inside the scrolled sheet at its bottom and top edges, the frame told by lattice:settings-viewport",
            all,
            json!({ "looks": looks, "triggers": triggers.len() }),
        );
        Ok(())
    }
}

/// This file's registration as the e2e module `settings_viewport`
/// (`registry.rs`).
pub(super) const MODULE: super::registry::Module = super::registry::Module {
    after: super::registry::After::Terminal,
    rank: 62,
    needs: &[],
    setup: true,
    covers: &[
        "src/settings/synara-settings-pane.tsx",
        "src/agent/synara-settings-layout.ts",
        "gpui/islands/agent/settings.tsx",
        "gpui/crates/lattice-gpui/src/settings/providers_pane.rs",
        "gpui/crates/lattice-webview/src/island/frame_probe.js",
    ],
    run: |run, cx, steps, _| Box::pin(run.settings_viewport(cx, steps)),
};
