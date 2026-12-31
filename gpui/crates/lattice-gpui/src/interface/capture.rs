//! A picture of the window after an interface change, for the agent to
//! check its work against.
//!
//! macOS asks the window server for the window's own image (`screencapture
//! -l`), which needs the window on an unlocked screen; where it cannot be
//! had, or on another system, the change is answered without a picture and
//! says so. The whole window is captured, not the part the change touched:
//! a region's rectangle is not known outside the view that draws it.

use gpui::{AnyWindowHandle, AsyncApp};

/// How long the window is given to draw the change before it is captured.
#[cfg(target_os = "macos")]
const SETTLE: std::time::Duration = std::time::Duration::from_millis(500);

/// The window as a PNG, base64-encoded.
#[cfg(target_os = "macos")]
#[allow(
    clippy::disallowed_methods,
    reason = "a temporary file of the app's own"
)]
pub async fn window_png(window: AnyWindowHandle, cx: &mut AsyncApp) -> Result<String, String> {
    use base64::Engine as _;

    cx.background_executor().timer(SETTLE).await;
    let number = cx
        .update(|cx| {
            window.update(cx, |_, window, _| {
                crate::native::native(window).map(crate::native::window_number)
            })
        })
        .map_err(|_| "the window is gone".to_string())?
        .map_err(|error| error.to_string())?;
    let path = std::env::temp_dir().join(format!("lattice-interface-{}.png", std::process::id()));
    let target = path.clone();
    let status = cx
        .background_executor()
        .spawn(async move {
            std::process::Command::new("screencapture")
                .args(["-x", "-o", "-t", "png", &format!("-l{number}")])
                .arg(&target)
                .status()
        })
        .await
        .map_err(|error| error.to_string())?;
    if !status.success() {
        return Err(format!("screencapture failed ({status})"));
    }
    let bytes = std::fs::read(&path).map_err(|error| error.to_string());
    let _ = std::fs::remove_file(&path);
    Ok(base64::engine::general_purpose::STANDARD.encode(bytes?))
}

#[cfg(not(target_os = "macos"))]
pub async fn window_png(_: AnyWindowHandle, _: &mut AsyncApp) -> Result<String, String> {
    Err("this system cannot capture the window".to_string())
}
