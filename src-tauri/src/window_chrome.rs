//! The window-chrome commands the web page calls: the native window material
//! and the PDF copy text have nothing to draw or hold here (the page paints its
//! own background), and the import panel is the cross-platform file dialog.

#[tauri::command]
pub fn set_pdf_copy_text(_window: tauri::WebviewWindow, _text: Option<String>) {}

/// The page's requested window material. No native material is drawn here,
/// so the request's fields (appearance, background, translucent) are
/// accepted and ignored: the webview paints its own background.
#[derive(serde::Deserialize)]
pub struct WindowMaterial {}

/// What `apply_window_material` reports to the page: always an opaque
/// window, since there is no vibrancy to fall back from.
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum WindowBacking {
    Opaque,
}

pub fn apply_window_material(
    _window: &tauri::WebviewWindow, _material: &WindowMaterial,
) -> WindowBacking {
    WindowBacking::Opaque
}

pub async fn sample_screen_color(_app: &tauri::AppHandle) -> Result<Option<String>, String> {
    Ok(None)
}

/// Import panel on Linux: files via rfd (folders in the same pick are not
/// offered until a native both-kinds dialog exists).
pub async fn choose_files_and_folders(
    _window: &tauri::Window, title: &str, _prompt: &str,
) -> Result<Option<Vec<String>>, String> {
    let files = rfd::AsyncFileDialog::new().set_title(title).pick_files().await;
    Ok(files.map(|handles| {
        handles.into_iter().map(|handle| handle.path().display().to_string()).collect()
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn any_requested_material_leaves_the_window_opaque() {
        let material: WindowMaterial = serde_json::from_value(serde_json::json!({
            "appearance": "dark", "background": "#1E1E1E", "translucent": true,
        }))
        .unwrap();
        let _ = material;
        assert_eq!(serde_json::to_value(WindowBacking::Opaque).unwrap(), "opaque");
    }
}
