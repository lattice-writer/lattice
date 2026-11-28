//! An island page's confirmation (`island:confirm`), asked in the app's
//! confirm dialog.

use gpui::App;
use serde_json::{Value, json};

/// An island page's `confirmAction` (`island:confirm`: its `ConfirmActionOptions`),
/// asked in the app's confirm dialog; `answer` gets `"confirm"` or `"cancel"`.
pub(crate) fn ask_page_confirm(
    payload: &Value,
    cx: &mut App,
    answer: impl Fn(Value, &mut App) + 'static,
) {
    let text = |key: &str| {
        payload
            .get(key)
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
            .map(str::to_string)
    };
    let message = text("message").unwrap_or_default();
    let (title, body) = match text("title") {
        Some(title) => (title, Some(message)),
        None => (message, None),
    };
    let mut question = crate::confirm::Confirm::new(title);
    if let Some(body) = body.filter(|body| !body.is_empty()) {
        question = question.body(body);
    }
    if let Some(label) = text("confirmLabel") {
        question = question.confirm_label(label);
    }
    if let Some(label) = text("cancelLabel") {
        question = question.cancel_label(label);
    }
    if payload.get("destructive").and_then(Value::as_bool) == Some(true) {
        question = question.destructive();
    }
    let answer = std::rc::Rc::new(answer);
    let cancelled = answer.clone();
    question = question
        .on_confirm(move |_, cx| answer(json!("confirm"), cx))
        .on_cancel(move |cx| cancelled(json!("cancel"), cx));
    crate::confirm::ask(question, cx);
}
