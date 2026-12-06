//! Lab-only (gpui-preview-7): the memory/CPU comparison's phases, matched to
//! the Tauri perf-lab `mem*` scenarios: idle 60 s, typing 60 s, PDF scroll
//! 60 s, Agent panel open 60 s. Writes each phase's epoch-ms window so an
//! outside sampler can slice its samples.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::Result;
use gpui::AsyncApp;
use serde_json::{Value, json};

use super::{Run, sleep};
use crate::native;
use gpui::{Entity, Subscription};
use std::{cell::RefCell, collections::BTreeMap, rc::Rc};

/// Lab-only (gpui-perf-pass): notifications of the views a keystroke may
/// touch, and GPUI's own frame counters, over one phase.
thread_local! {
    static LAST_KEY: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) };
    static OFFSETS: RefCell<BTreeMap<(&'static str, u64), u64>> = RefCell::new(BTreeMap::new());
    static EVENTS: RefCell<BTreeMap<(String, u64), u64>> = RefCell::new(BTreeMap::new());
}

struct Probe {
    counts: Rc<RefCell<BTreeMap<&'static str, u64>>>,
    _subs: Vec<Subscription>,
}

fn bucket(ms: u64) -> u64 {
    if ms < 2 {
        ms
    } else if ms < 20 {
        ms / 5 * 5
    } else if ms < 120 {
        ms / 20 * 20
    } else {
        120
    }
}

fn note_offset(name: String) {
    if let Some(at) = LAST_KEY.with(|k| k.get()) {
        let b = bucket(at.elapsed().as_millis() as u64);
        EVENTS.with(|o| *o.borrow_mut().entry((name, b)).or_default() += 1);
    }
}

fn watch<T: 'static>(
    subs: &mut Vec<Subscription>,
    counts: &Rc<RefCell<BTreeMap<&'static str, u64>>>,
    name: &'static str,
    entity: &Entity<T>,
    cx: &mut gpui::App,
) {
    let counts = counts.clone();
    subs.push(cx.observe(entity, move |_, _| {
        *counts.borrow_mut().entry(name).or_default() += 1;
        if let Some(at) = LAST_KEY.with(|k| k.get()) {
            let ms = at.elapsed().as_millis() as u64;
            let bucket = if ms < 2 {
                ms
            } else if ms < 20 {
                ms / 5 * 5
            } else if ms < 120 {
                ms / 20 * 20
            } else {
                120
            };
            OFFSETS.with(|o| *o.borrow_mut().entry((name, bucket)).or_default() += 1);
        }
    }));
}

fn epoch_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}

/// LAB: the shell's renders, counted in \`shell/render.rs\`.
pub(crate) static SHELL_RENDERS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

impl Run {
    fn probe_start(
        &self,
        editor: &Entity<crate::editor_panel::EditorPanel>,
        cx: &mut AsyncApp,
    ) -> Probe {
        let counts: Rc<RefCell<BTreeMap<&'static str, u64>>> = Rc::default();
        let mut subs = Vec::new();
        cx.update(|cx| {
            let shell = self.shell.read(cx);
            let (pdf, tree, papers, workspace, words, build) = (
                shell.pdf().clone(),
                shell.file_tree().clone(),
                shell.papers().clone(),
                shell.workspace().clone(),
                shell.words().clone(),
                shell.build_panel().clone(),
            );
            let panel = editor.read(cx);
            let (zed, lattice) = (panel.editor().clone(), panel.lattice_editor().clone());
            let buffer = zed.read(cx).buffer().clone();
            watch(&mut subs, &counts, "shell", &self.shell, cx);
            watch(&mut subs, &counts, "editor_panel", editor, cx);
            watch(&mut subs, &counts, "zed_editor", &zed, cx);
            watch(&mut subs, &counts, "lattice_editor", &lattice, cx);
            watch(&mut subs, &counts, "multibuffer", &buffer, cx);
            watch(&mut subs, &counts, "pdf", &pdf, cx);
            watch(&mut subs, &counts, "file_tree", &tree, cx);
            watch(&mut subs, &counts, "papers", &papers, cx);
            watch(&mut subs, &counts, "workspace", &workspace, cx);
            watch(&mut subs, &counts, "words", &words, cx);
            watch(&mut subs, &counts, "build_panel", &build, cx);
            subs.push(cx.subscribe(&zed, |_, event: &editor::EditorEvent, _| {
                let name = format!("{event:?}");
                note_offset(format!(
                    "ev:{}",
                    name.split([' ', '{', '(']).next().unwrap_or("")
                ));
            }));
            if let Some(single) = buffer.read(cx).as_singleton() {
                subs.push(
                    cx.subscribe(&single, |_, event: &language::BufferEvent, _| {
                        let name = format!("{event:?}");
                        note_offset(format!(
                            "buf:{}",
                            name.split([' ', '{', '(']).next().unwrap_or("")
                        ));
                    }),
                );
            }
            let counters = crate::status_counters::project_counters(cx);
            watch(&mut subs, &counts, "counters", &counters, cx);
        });
        self.with_window(cx, |_, window, _| window.reset_layout_stats())
            .ok();
        SHELL_RENDERS.store(0, std::sync::atomic::Ordering::Relaxed);
        Probe {
            counts,
            _subs: subs,
        }
    }

    fn probe_finish(&self, probe: Probe, cx: &mut AsyncApp) -> Value {
        let stats = self
            .with_window(cx, |_, window, _| format!("{:?}", window.layout_stats()))
            .unwrap_or_default();
        let counts = probe.counts.borrow().clone();
        let offsets: BTreeMap<String, u64> = OFFSETS
            .with(|o| std::mem::take(&mut *o.borrow_mut()))
            .into_iter()
            .map(|((n, b), c)| (format!("{n}@{b:03}ms"), c))
            .collect();
        let events: BTreeMap<String, u64> = EVENTS
            .with(|o| std::mem::take(&mut *o.borrow_mut()))
            .into_iter()
            .map(|((n, b), c)| (format!("{n}@{b:03}ms"), c))
            .collect();
        LAST_KEY.with(|k| k.set(None));
        json!({ "shell_renders": SHELL_RENDERS.load(std::sync::atomic::Ordering::Relaxed), "notifies": counts, "layout_stats": stats, "offsets": offsets, "events": events })
    }

    pub(super) async fn memcmp(&self, cx: &mut AsyncApp) -> Result<Value> {
        // Startup (gpui-perf-pass): the epoch ms at which the project is open
        // and at which the PDF first has pages drawn; the launcher records
        // the launch epoch beside it.
        let mut root_at = None;
        let mut pdf_at = None;
        let wait_began = Instant::now();
        while wait_began.elapsed() < Duration::from_secs(30) && pdf_at.is_none() {
            let (has_root, drawn) = cx.update(|cx| {
                let shell = self.shell.read(cx);
                (
                    shell.root(cx).is_some(),
                    shell.pdf().read(cx).pages_drawn(cx),
                )
            });
            if has_root && root_at.is_none() {
                root_at = Some(epoch_ms());
            }
            if drawn > 0 {
                pdf_at = Some(epoch_ms());
            }
            sleep(cx, Duration::from_millis(10)).await;
        }
        let root = self.root(cx).await?;
        let PHASE = Duration::from_secs(
            std::env::var("LATTICE_MEMCMP_SECS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(60),
        );
        let mut phases = Vec::new();
        phases.push(json!({ "phase": "startup", "root_at": root_at, "pdf_at": pdf_at, "start": 0, "end": 0 }));
        // Settle: the project, its main document and its PDF shown.
        sleep(cx, Duration::from_secs(20)).await;
        let main = std::env::var("LATTICE_MEMCMP_MAIN").unwrap_or_else(|_| "Paper.tex".into());
        let editor = self.open(cx, &root.join(&main), Some(200))?;
        sleep(cx, Duration::from_secs(5)).await;

        let probe = self.probe_start(&editor, cx);
        let start = epoch_ms();
        // LATTICE_MEMCMP_ONLY_SCROLL: skip idle and typing (profiling only).
        let only_scroll = std::env::var_os("LATTICE_MEMCMP_ONLY_SCROLL").is_some();
        sleep(
            cx,
            if only_scroll {
                Duration::from_secs(1)
            } else {
                PHASE
            },
        )
        .await;
        let probed = self.probe_finish(probe, cx);
        phases.push(json!({ "phase": "idle", "start": start, "end": epoch_ms(), "probe": probed }));

        // Typing: click into the editor, then one key every 110 ms.
        let native = self.native(cx)?;
        let bounds = cx.update(|cx| editor.read(cx).editor().read(cx).last_bounds().copied());
        if let Some(bounds) = bounds {
            native::send_click(native, bounds.center())?;
        }
        sleep(cx, Duration::from_millis(500)).await;
        let before = self.editor_text(cx, &editor).len();
        let nopump = std::env::var_os("LATTICE_MEMCMP_NOPUMP").is_some();
        let phrase: Vec<char> = "the quick brown fox jumps over lazy dogs "
            .chars()
            .collect();
        let probe = self.probe_start(&editor, cx);
        let start = epoch_ms();
        let began = Instant::now();
        let mut keys = 0usize;
        while !only_scroll && began.elapsed() < PHASE {
            // LATTICE_MEMCMP_NOPUMP: the key alone, the window drawing on
            // its own frames as it does for a writer (no forced full redraw).
            LAST_KEY.with(|k| k.set(Some(Instant::now())));
            if nopump {
                native::send_key(native, phrase[keys % phrase.len()], false)?;
            } else {
                self.press(cx, phrase[keys % phrase.len()], false).await?;
            }
            keys += 1;
            sleep(cx, Duration::from_millis(110)).await;
        }
        let inserted = self.editor_text(cx, &editor).len() as i64 - before as i64;
        let probed = self.probe_finish(probe, cx);
        phases.push(json!({ "phase": "typing", "start": start, "end": epoch_ms(), "keys": keys, "inserted": inserted, "probe": probed }));
        sleep(cx, Duration::from_secs(10)).await;
        // LAB: LATTICE_MEMCMP_BUILDS=n: n builds back to back, the window's
        // frames and views built while they run.
        if let Some(n) = std::env::var("LATTICE_MEMCMP_BUILDS").ok().and_then(|v| v.parse::<usize>().ok()) {
            let probe = self.probe_start(&editor, cx);
            let start = epoch_ms();
            let mut running_ms = 0u128;
            for _ in 0..n {
                let before = cx.update(|cx| self.shell.read(cx).build_panel().read(cx).builds());
                self.with_window(cx, |shell, window, cx| {
                    let focus = gpui::Focusable::focus_handle(shell.read(cx), cx);
                    focus.dispatch_action(&crate::shell::Build, window, cx)
                })?;
                let began = Instant::now();
                while began.elapsed() < Duration::from_secs(60)
                    && cx.update(|cx| self.shell.read(cx).build_panel().read(cx).builds()) == before
                {
                    sleep(cx, Duration::from_millis(5)).await;
                }
                running_ms += began.elapsed().as_millis();
                sleep(cx, Duration::from_millis(300)).await;
            }
            let probed = self.probe_finish(probe, cx);
            phases.push(json!({ "phase": "builds", "start": start, "end": epoch_ms(), "builds": n, "running_ms": running_ms as u64, "probe": probed }));
            sleep(cx, Duration::from_secs(5)).await;
        }
        if std::env::var_os("LATTICE_MEMCMP_SHORT").is_some() {
            return Ok(json!({ "scenario": "memcmp", "phases": phases }));
        }

        // PDF scroll: down 150 wheel steps of 40 px 16 ms apart, then up, for 60 s.
        let view = cx.update(|cx| self.shell.read(cx).pdf().read(cx).live_view().clone());
        let center = cx.update(|cx| view.read(cx).viewport_bounds().center());
        let top_before = cx.update(|cx| view.read(cx).scroll_top());
        let viewport = cx.update(|cx| view.read(cx).viewport_bounds());
        let window_size = self.with_window(cx, |_, window, _| window.viewport_size())?;
        let pdf_visible = cx.update(|cx| self.shell.read(cx).pdf().read(cx).pages_drawn(cx));
        for _ in 0..10 {
            native::send_wheel(native, center, -40)?;
            sleep(cx, Duration::from_millis(16)).await;
        }
        sleep(cx, Duration::from_millis(300)).await;
        let probe_down = cx.update(|cx| view.read(cx).scroll_top());
        for _ in 0..10 {
            native::send_wheel(native, center, 40)?;
            sleep(cx, Duration::from_millis(16)).await;
        }
        sleep(cx, Duration::from_millis(300)).await;
        let probe_up = cx.update(|cx| view.read(cx).scroll_top());
        let diag = json!({ "viewport": format!("{viewport:?}"), "window": format!("{window_size:?}"), "pages_drawn": pdf_visible, "probe_down_neg40": probe_down, "probe_up_pos40": probe_up });
        let mut max_top = top_before.max(probe_down).max(probe_up);
        // Wheel mode: below the build's problems popover that the
        // project's failed build opens over the middle of the pages.
        let center = if std::env::var_os("LATTICE_MEMCMP_WHEEL").is_some() {
            gpui::point(viewport.center().x, viewport.bottom() - gpui::px(60.))
        } else {
            center
        };
        if std::env::var_os("LATTICE_MEMCMP_WHEEL").is_some() {
            // The pointer rests over the pages, as a reader's does.
            native::send_mouse(native, native::Mouse::Moved, center)?;
            sleep(cx, Duration::from_millis(500)).await;
            if let Ok(out) = std::env::var("LATTICE_MEMCMP_SHOT") {
                self.capture(cx, &out).await?;
            }
        }
        let probe = self.probe_start(&editor, cx);
        let live_notifies: Rc<RefCell<BTreeMap<&'static str, u64>>> = probe.counts.clone();
        let mut live_sub = Vec::new();
        cx.update(|cx| watch(&mut live_sub, &live_notifies, "pdf_live", &view, cx));
        let renders_before = cx.update(|cx| view.read(cx).stats().renders);
        let start = epoch_ms();
        let began = Instant::now();
        let mut events = 0usize;
        'scroll: loop {
            for dy in [-40, 40] {
                for _ in 0..150 {
                    if began.elapsed() >= PHASE {
                        break 'scroll;
                    }
                    // LATTICE_MEMCMP_WHEEL: real wheel events, as a trackpad sends them.
                    if std::env::var_os("LATTICE_MEMCMP_WHEEL").is_some() {
                        let view2 = view.clone();
                        self.with_window(cx, move |_, window, cx| {
                            let before = view2.read(cx).scroll_top();
                            let result = window.dispatch_event(
                                gpui::PlatformInput::Scroll(gpui::ScrollEvent {
                                    position: center,
                                    delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.), gpui::px(dy as f32))),
                                    touch_phase: gpui::TouchPhase::Moved,
                                    ..Default::default()
                                }),
                                cx,
                            );
                            if events < 3 {
                                eprintln!("memcmp-wheel: at {center:?} dy {dy} propagate {} prevented {} top {before} -> {} mouse {:?}", result.propagate, result.default_prevented, view2.read(cx).scroll_top(), window.mouse_position());
                            }
                        })?;
                    } else {
                        self.with_window(cx, {
                            let view = view.clone();
                            move |_, _, cx| {
                                view.update(cx, |view, cx| view.lab_scroll_by(-(dy as f32), cx))
                            }
                        })?;
                    }
                    events += 1;
                    sleep(cx, Duration::from_millis(16)).await;
                }
                max_top = max_top.max(cx.update(|cx| view.read(cx).scroll_top()));
            }
        }
        let renders = cx.update(|cx| view.read(cx).stats().renders) - renders_before;
        drop(live_sub);
        let probed = self.probe_finish(probe, cx);
        phases.push(json!({ "phase": "pdfScroll", "probe": probed, "renders": renders, "start": start, "end": epoch_ms(), "events": events, "top_before": top_before, "max_top": max_top, "pages": cx.update(|cx| view.read(cx).page_count()), "diag": diag }));
        sleep(cx, Duration::from_secs(5)).await;

        // The Agent panel shown, its runtime started, then 60 s of rest.
        self.with_window(cx, |shell, window, cx| {
            shell.update(cx, |shell, cx| shell.show_view("agent", true, window, cx))
        })?;
        let shown = epoch_ms();
        sleep(cx, Duration::from_secs(20)).await;
        let start = epoch_ms();
        sleep(cx, PHASE).await;
        phases.push(json!({ "phase": "agent", "shown": shown, "start": start, "end": epoch_ms() }));
        Ok(json!({ "scenario": "memcmp", "phases": phases }))
    }
}
