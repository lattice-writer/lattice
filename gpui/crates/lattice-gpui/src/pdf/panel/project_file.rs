//! The tab of a PDF that is a file of the project: the name it takes from
//! its path, and following that file when it is renamed or moved.

use std::path::{Path, PathBuf};

use gpui::{Context, SharedString};

use super::{PdfPanel, PdfPanelKind};

/// The tab name of a project's PDF file.
pub(super) fn label(path: &Path) -> SharedString {
    path.file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| "PDF".into())
        .into()
}

impl PdfPanel {
    /// The project PDF this tab shows was renamed or moved: the pages stay
    /// as they are, and a later change on disk is read from `path`.
    pub fn moved_to(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.label = label(&path);
        self.source = Some(path.clone());
        self.view.update(cx, |view, cx| {
            view.source = Some(path.clone());
            // The disk watcher may have seen the old path go first.
            view.set_notice(None, cx);
        });
        self.kind = PdfPanelKind::File(path);
        cx.notify();
    }
}
