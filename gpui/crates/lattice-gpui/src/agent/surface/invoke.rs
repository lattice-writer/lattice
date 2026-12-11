//! The page's `invoke`s (`tauri:invoke`): those that need a window or the
//! app here (the save panel, web links, the clipboard, the dropped files'
//! bytes, the annotations' store and rounds), the page preview's through its deck, the rest by `commands.rs`.

use std::path::Path;

use gpui::{Context, Window};
use lattice_settings::LinkDestination;
use serde_json::{Value, json};

use super::{
    super::commands, SurfaceEvent, SurfaceKind, SynaraSurface, documents, events::is_web_link,
};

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
                if is_web_link(&url) {
                    self.open_link(url, None, cx);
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
            // log plugin (`app-log-store.ts`'s file queue): into the log file
            // that Settings › Logs' Open log folder and the support bundle read.
            "plugin:log|log" => {
                if let Some(line) = page_log_line(&args) {
                    crate::app_log::write_page_line(&line, cx);
                }
                self.respond(id, Ok(Value::Null), cx);
            }
            // The project's annotations, through the window's store
            // (`annotations.rs`).
            "list_annotations" => self.list_annotations(id, cx),
            // The conversation's interface tools (`interface.rs`).
            "interface_tool" => self.interface_tool(id, &args, cx),
            "record_annotation_tool" => self.record_annotation_tool(id, &args, cx),
            // The bytes of the Finder drop that just happened (`drops.rs`).
            "read_agent_composer_files" => self.read_dropped(id, cx),
            // Whether the Agent may read a folder outside the project
            // (\`read_folders.rs\`).
            "request_agent_folder_access" => self.request_folder_access(id, &args, cx),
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

impl SynaraSurface {
    /// Open the web link `url` the page sent, `destination` being where the
    /// link's own Open link in menu sent it. The window decides
    /// (`shell/browser_flow.rs`), except for Settings › Providers, whose
    /// dialog stands over the window: its links go to the default browser.
    pub(super) fn open_link(
        &mut self,
        url: String,
        destination: Option<LinkDestination>,
        cx: &mut Context<Self>,
    ) {
        if self.kind == SurfaceKind::Settings {
            if let Err(error) = crate::opener::open_url(&url, cx) {
                log::warn!("settings: could not open a link: {error}");
            }
            return;
        }
        cx.emit(SurfaceEvent::OpenLink { url, destination });
    }
}

/// The line the page's `plugin:log|log` carries (the Tauri log plugin's
/// `message`, which the page built and which names its own level), or nothing
/// for a call that has none.
fn page_log_line(args: &Value) -> Option<String> {
    let line = args
        .get("message")
        .and_then(Value::as_str)?
        .trim()
        .to_string();
    (!line.is_empty()).then_some(line)
}

#[cfg(test)]
mod tests {
    use super::page_log_line;
    use serde_json::json;

    /// The page's `plugin:log|log` is answered, not refused: its message is
    /// the line, and a call carrying none is answered without one.
    #[test]
    fn the_pages_log_line_is_read_not_refused() {
        assert_eq!(
            page_log_line(&json!({
                "level": 5,
                "message": "{\"schema_version\":1,\"event\":\"app.notification\"}",
                "location": "app-log-store.ts:268",
            })),
            Some("{\"schema_version\":1,\"event\":\"app.notification\"}".to_string())
        );
        assert_eq!(
            page_log_line(&json!({ "level": 3, "message": " info line " })),
            Some("info line".to_string())
        );
        assert_eq!(page_log_line(&json!({ "level": 3, "message": "  " })), None);
        assert_eq!(page_log_line(&json!({ "level": 3 })), None);
        assert_eq!(page_log_line(&json!({ "message": 4 })), None);
    }
}
