//! What a panel's page said and how it is doing, kept for the agent that
//! wrote it. The panel (`plugin_panel.rs`) writes here as its page loads,
//! logs and fails, and the panel tools read it after a reload to answer with
//! the page's console, so the agent can fix what is wrong.
//!
//! It is kept per panel, apart from the panel's view, so it is there while
//! the panel is hidden, hibernating or not yet built.

use std::collections::{HashMap, VecDeque};

use gpui::{App, Global};
use serde_json::{Value, json};

/// The lines kept per panel; the oldest go first.
const KEPT: usize = 50;
/// The longest one line is kept.
const LINE: usize = 600;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub level: String,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct State {
    /// Bumped each time the page is built again, so a reader knows the state
    /// it sees is the new page's.
    pub generation: u64,
    /// `loading`, `running`, `failed` or `unavailable`.
    pub health: String,
    /// Why the page failed, when it did.
    pub error: Option<String>,
    pub lines: VecDeque<Line>,
}

#[derive(Default)]
struct Panels(HashMap<(String, String), State>);

impl Global for Panels {}

fn panels(cx: &mut App) -> &mut HashMap<(String, String), State> {
    if cx.try_global::<Panels>().is_none() {
        cx.set_global(Panels::default());
    }
    &mut cx.global_mut::<Panels>().0
}

fn key(plugin: &str, panel: &str) -> (String, String) {
    (plugin.to_string(), panel.to_string())
}

/// A page is built again: its lines and failure are the old page's, and the
/// generation moves on.
pub fn begin(plugin: &str, panel: &str, cx: &mut App) {
    let state = panels(cx).entry(key(plugin, panel)).or_default();
    state.generation += 1;
    state.health = "loading".into();
    state.error = None;
    state.lines.clear();
}

/// How the panel is now. Written every frame it draws, so it changes the
/// record only when the answer differs.
pub fn set_health(plugin: &str, panel: &str, health: &str, error: Option<&str>, cx: &mut App) {
    let state = panels(cx).entry(key(plugin, panel)).or_default();
    if state.health != health || state.error.as_deref() != error {
        state.health = health.to_string();
        state.error = error.map(str::to_string);
    }
}

/// A line the page wrote to its console, or an error it raised.
pub fn push(plugin: &str, panel: &str, level: &str, text: &str, cx: &mut App) {
    let state = panels(cx).entry(key(plugin, panel)).or_default();
    if state.lines.len() == KEPT {
        state.lines.pop_front();
    }
    let text: String = text.chars().take(LINE).collect();
    state.lines.push_back(Line {
        level: level.to_string(),
        text,
    });
}

pub fn read(plugin: &str, panel: &str, cx: &mut App) -> State {
    panels(cx)
        .get(&key(plugin, panel))
        .cloned()
        .unwrap_or_default()
}

/// The panel is gone: nothing of it is kept.
pub fn forget(plugin: &str, cx: &mut App) {
    panels(cx).retain(|(owner, _), _| owner != plugin);
}

impl State {
    /// The lines as the tools answer them.
    pub fn console(&self) -> Value {
        Value::Array(
            self.lines
                .iter()
                .map(|line| json!({ "level": line.level, "text": line.text }))
                .collect(),
        )
    }

    /// Whether the page has finished loading: it runs, or it failed (or is
    /// gone), and either is an answer to give.
    pub fn settled(&self) -> bool {
        matches!(self.health.as_str(), "running" | "failed" | "unavailable")
    }
}
