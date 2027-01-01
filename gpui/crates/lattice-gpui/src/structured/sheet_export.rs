//! A sheet's Excel export: the save panel its page asks for, then the
//! workbook it sends.

use lattice_editor::write::{disk, permit_export};
use std::path::{Path, PathBuf};

use base64::Engine as _;
use gpui::{AppContext as _, Context, Window};
use serde_json::{Value, json};

use super::StructuredDocument;

impl StructuredDocument {
    /// The native save panel (`@tauri-apps/plugin-dialog`'s `save`): the
    /// path chosen, or `null` when cancelled.
    pub(super) fn save_panel(
        &mut self,
        id: u64,
        args: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let options = args.get("options").cloned().unwrap_or(Value::Null);
        let suggested = options
            .get("defaultPath")
            .and_then(Value::as_str)
            .map(|path| {
                Path::new(path)
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default()
            })
            .filter(|name| !name.is_empty());
        let directory = dirs::document_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| self.root.clone());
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

    /// `unasked_replacement`: the file the page's save would replace without
    /// the panel having asked, for the page to ask about.
    pub(super) fn unasked_replacement(&mut self, id: u64, args: &Value, cx: &mut Context<Self>) {
        self.respond(id, unasked_replacement(args), cx);
    }

    /// `save_xlsx`: the workbook's bytes written where the writer chose,
    /// checked as the Tauri app checks them (lattice-core's `export::save`).
    pub(super) fn save_xlsx(&mut self, id: u64, payload: &Value, cx: &mut Context<Self>) {
        let request = xlsx_request(payload);
        let this = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            let result = match request {
                Ok((chosen, bytes)) => {
                    match cx.update(|cx| permit_export(&chosen, &lattice_core::export::XLSX, cx)) {
                        Ok((permit, destination)) => {
                            cx.background_spawn(async move {
                                disk::save_export(
                                    &permit,
                                    &destination,
                                    &bytes,
                                    &lattice_core::export::XLSX,
                                )
                            })
                            .await
                        }
                        Err(message) => Err(message),
                    }
                }
                Err(error) => Err(error),
            };
            this.update(cx, |this, cx| {
                this.respond(id, result.map(Value::String), cx)
            })
            .ok();
        })
        .detach();
    }
}

/// The `unasked_replacement` command's answer, as the Tauri app's: a path, or
/// `null`.
pub(crate) fn unasked_replacement(args: &Value) -> Result<Value, String> {
    let text = |key: &str| args.get(key).and_then(Value::as_str).unwrap_or_default();
    let taken =
        lattice_core::export::unasked_replacement(Path::new(text("destination")), text("kind"))?;
    Ok(json!(taken.map(|path| path.to_string_lossy().into_owned())))
}

/// `save_xlsx`'s destination (a base64 UTF-8 header, `x-xlsx-destination`)
/// and the workbook's bytes (the request body, base64 over the bridge).
fn xlsx_request(payload: &Value) -> Result<(PathBuf, Vec<u8>), String> {
    let engine = base64::engine::general_purpose::STANDARD;
    let destination = payload
        .get("headers")
        .and_then(|headers| headers.get("x-xlsx-destination"))
        .and_then(Value::as_str)
        .and_then(|encoded| engine.decode(encoded).ok())
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .filter(|path| !path.is_empty())
        .ok_or_else(|| "Choose where to export the Excel workbook.".to_string())?;
    let bytes = payload
        .get("base64")
        .and_then(Value::as_str)
        .and_then(|encoded| engine.decode(encoded).ok())
        .ok_or_else(|| "The Excel workbook was not sent as binary data.".to_string())?;
    Ok((PathBuf::from(destination), bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_xlsx_export_names_its_destination_and_carries_its_bytes() {
        let engine = base64::engine::general_purpose::STANDARD;
        let payload = json!({
            "headers": { "x-xlsx-destination": engine.encode("/tmp/结果.xlsx") },
            "base64": engine.encode(b"PK\x03\x04"),
        });
        let (destination, bytes) = xlsx_request(&payload).unwrap();
        assert_eq!(destination, PathBuf::from("/tmp/结果.xlsx"));
        assert_eq!(bytes, b"PK\x03\x04");
        assert!(xlsx_request(&json!({ "base64": "" })).is_err());
        assert!(
            xlsx_request(&json!({ "headers": { "x-xlsx-destination": engine.encode("/x.xlsx") } }))
                .is_err()
        );
    }
}
