//! The page's `invoke`s (`tauri:invoke`): those that need a window or the
//! app here (the save panel, the browser, the clipboard, the dropped files'
//! bytes, the annotations' store and rounds), the page preview's through its deck, the rest by `commands.rs`.

use std::path::Path;

use gpui::{Context, Window};
use serde_json::{Value, json};

use super::{super::commands, SynaraSurface, documents};

impl SynaraSurface {
    pub(super) fn invoke(
        &mut self,
        id: u64,
        payload: Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let command = payload
            .get("command")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let args = payload.get("args").cloned().unwrap_or(Value::Null);
        let text = |key: &str| args.get(key).and_then(Value::as_str).map(str::to_string);
        match command.as_str() {
            "plugin:dialog|save" => {
                let suggested = args
                    .get("options")
                    .and_then(|options| options.get("defaultPath"))
                    .and_then(Value::as_str)
                    .and_then(|path| Path::new(path).file_name())
                    .map(|name| name.to_string_lossy().into_owned());
                let directory = dirs::document_dir()
                    .or_else(dirs::home_dir)
                    .or_else(|| self.root.clone())
                    .unwrap_or_default();
                let chosen = cx.prompt_for_new_path(&directory, suggested.as_deref());
                cx.spawn_in(window, async move |this, cx| {
                    let answer = match chosen.await {
                        Ok(Ok(Some(path))) => Ok(json!(path.to_string_lossy())),
                        Ok(Ok(None)) | Err(_) => Ok(Value::Null),
                        Ok(Err(error)) => Err(format!("{error:#}")),
                    };
                    this.update(cx, |this, cx| this.respond(id, answer, cx))
                        .ok();
                })
                .detach();
            }
            // Web links only: WebKit does not hand an embedded frame's
            // `_blank` navigation to the browser, so the host does.
            "plugin:opener|open_url" => {
                let url = text("url").unwrap_or_default();
                let lower = url.to_ascii_lowercase();
                if lower.starts_with("https://") || lower.starts_with("http://") {
                    cx.open_url(&url);
                    self.respond(id, Ok(Value::Null), cx);
                } else {
                    self.respond(id, Err("Only web links open in the browser.".into()), cx);
                }
            }
            "plugin:clipboard-manager|write_text" => {
                let text = text("text").unwrap_or_default();
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
                self.respond(id, Ok(Value::Null), cx);
            }
            // The page's own log lines, which it writes through the Tauri app's
            // log plugin (`app-log-store.ts`'s file queue): into the app's log
            // file, where Settings › Logs and the support bundle read them.
            "plugin:log|log" => {
                if let Some((level, line)) = page_log_line(&args) {
                    crate::app_log::write_page_line(level, &line, cx);
                }
                self.respond(id, Ok(Value::Null), cx);
            }
            // The project's annotations, through the window's store
            // (`annotations.rs`).
            "list_annotations" => self.list_annotations(id, cx),
            "record_annotation_tool" => self.record_annotation_tool(id, &args, cx),
            // The bytes of the Finder drop that just happened (`drops.rs`).
            "read_agent_composer_files" => self.read_dropped(id, cx),
            _ if documents::is_presentation(&command) => self.invoke_deck(id, &command, &args, cx),
            _ if commands::handles(&command) => {
                let Some(root) = self.root.clone() else {
                    self.respond(id, Err("No project is open.".into()), cx);
                    return;
                };
                let task = commands::invoke(&root, &command, &payload, cx);
                let ensures = command == "synara_ensure_ready";
                cx.spawn(async move |this, cx| {
                    let result = task.await;
                    this.update(cx, |this, cx| {
                        // The frame may load the runtime's origin, and nothing
                        // else, before the page learns where it is.
                        if ensures
                            && let Ok(info) = &result
                            && let Some(origin) = info.get("origin").and_then(Value::as_str)
                            && let Some(island) = &this.island
                        {
                            island.update(cx, |island, _| island.allow_frame_origin(origin));
                        }
                        this.respond(id, result, cx);
                    })
                    .ok();
                })
                .detach();
            }
            _ => {
                log::warn!("{}: refused {command}", self.kind.name());
                self.respond(
                    id,
                    Err(format!(
                        "{} has no {command} yet",
                        crate::flavor::current().name
                    )),
                    cx,
                );
            }
        }
    }
}

/// The level and line of the page's `plugin:log|log` (the Tauri log plugin's
/// arguments: `level` 1 trace … 5 error, and the message it already built),
/// or nothing for a call carrying no message.
fn page_log_line(args: &Value) -> Option<(log::Level, String)> {
    let line = args
        .get("message")
        .and_then(Value::as_str)?
        .trim()
        .to_string();
    if line.is_empty() {
        return None;
    }
    let level = match args.get("level").and_then(Value::as_u64) {
        Some(5) => log::Level::Error,
        Some(4) => log::Level::Warn,
        Some(2) => log::Level::Debug,
        Some(1) => log::Level::Trace,
        _ => log::Level::Info,
    };
    Some((level, line))
}

#[cfg(test)]
mod tests {
    use super::page_log_line;
    use serde_json::json;

    /// The page's `plugin:log|log` is answered, not refused: its level number
    /// and message become a log line, and nothing else does.
    #[test]
    fn the_pages_log_line_is_read_not_refused() {
        let level_and_line = page_log_line(&json!({
            "level": 5,
            "message": "{\"schema_version\":1,\"event\":\"app.notification\"}",
            "location": "app-log-store.ts:268",
        }));
        assert_eq!(
            level_and_line,
            Some((
                log::Level::Error,
                "{\"schema_version\":1,\"event\":\"app.notification\"}".to_string()
            ))
        );
        assert_eq!(
            page_log_line(&json!({ "level": 3, "message": "info line" })),
            Some((log::Level::Info, "info line".to_string()))
        );
        assert_eq!(
            page_log_line(&json!({ "level": 4, "message": "a warning" })),
            Some((log::Level::Warn, "a warning".to_string()))
        );
        assert_eq!(page_log_line(&json!({ "level": 3, "message": "  " })), None);
        assert_eq!(page_log_line(&json!({ "level": 3 })), None);
    }
}
