//! The Agent's provider usage, as the Synara page last reported it, for a
//! panel that reads `app.agent-usage`.
//!
//! The runtime already caches each provider's usage while it runs, and the
//! page posts that cache as `agent:usage` when it changes. This module only
//! keeps the last snapshot: it never asks the runtime to fetch or refresh
//! anything, so a panel reading it causes no provider request and no extra
//! Keychain read.

use gpui::{App, Global};
use serde_json::{Value, json};

#[derive(Default)]
struct Last(Option<Value>);

impl Global for Last {}

/// The most providers one snapshot keeps, so a bad page cannot grow it.
const PROVIDERS: usize = 16;

/// Keep the page's snapshot: `{ providers: [...] }`, each entry an object.
/// Anything else is ignored and the last good snapshot stays.
pub fn set(payload: &Value, cx: &mut App) {
    let Some(providers) = payload.get("providers").and_then(Value::as_array) else {
        return;
    };
    let providers: Vec<Value> = providers
        .iter()
        .filter(|provider| provider.is_object())
        .take(PROVIDERS)
        .cloned()
        .collect();
    cx.set_global(Last(Some(
        json!({ "available": true, "providers": providers }),
    )));
}

/// What `app.agent-usage` answers: the last snapshot, or `available: false`
/// until the page has reported one.
pub fn read(cx: &App) -> Value {
    cx.try_global::<Last>()
        .and_then(|last| last.0.clone())
        .unwrap_or_else(|| json!({ "available": false }))
}
