//! An Open Slide deck's exports (Export as PDF, HTML, PPTX), which its page
//! downloads or prints: the paper the PDF prints on, and what is said when a
//! file could not be saved.

use std::path::Path;

use gpui::App;
use lattice_i18n::t;
use lattice_ui::components::ToastLevel;
use lattice_webview::FramePrint;

use crate::notices;

/// The PDF of the deck at `relative`, named as Open Slide names its other
/// exports, after the deck's folder. A slide is 1920×1080 CSS pixels and
/// WebKit lays a page out 1.25 times as wide as its paper, so this paper takes
/// one slide a page.
pub(super) fn print(relative: &str) -> FramePrint {
    let deck = Path::new(relative)
        .parent()
        .and_then(Path::file_name)
        .map(|name| name.to_string_lossy().into_owned());
    FramePrint {
        name: deck.unwrap_or_else(|| "slides".into()),
        paper: (1920. / 1.25, 1080. / 1.25),
    }
}

/// Say that a file the page saves is not at `path`, and why.
pub(super) fn not_saved(path: &Path, reason: Option<&str>, cx: &mut App) {
    let detail = match reason {
        Some(reason) => format!("{}\n{reason}", path.display()),
        None => path.display().to_string(),
    };
    notices::show(
        notices::Notice::new(ToastLevel::Warning, t!("Couldn’t save"))
            .detail(detail)
            .source(t!("Files")),
        cx,
    );
}
