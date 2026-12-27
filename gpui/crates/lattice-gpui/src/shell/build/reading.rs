//! What a build reads of the open editors, all of it at one moment.

use std::collections::HashMap;

use gpui::{App, Entity};
use lattice_core::project::is_typst_path;

use crate::editor_panel::{EditorPanel, scroll_sync::Written};

/// The text of every open source as diagnostics quote it, the `.typ` buffers a
/// Typst compile reads in place of the disk, and those buffers as they are
/// now, to carry line numbers from when the PDF scrolls with them.
pub(super) fn open_sources(
    editors: &[Entity<EditorPanel>],
    cx: &App,
) -> (
    HashMap<String, String>,
    HashMap<String, String>,
    HashMap<String, Written>,
) {
    let (mut saved, mut overlay, mut typed) = (HashMap::new(), HashMap::new(), HashMap::new());
    for editor in editors {
        let editor = editor.read(cx);
        let path = editor.relative().to_string();
        let lower = path.to_ascii_lowercase();
        if is_typst_path(&lower) {
            let written = editor.typed(cx);
            saved.insert(path.clone(), written.text.clone());
            overlay.insert(path.clone(), written.text.clone());
            typed.insert(path, written);
        } else if lower.ends_with(".tex") || lower.ends_with(".bib") {
            saved.insert(path, editor.editor().read(cx).text(cx));
        }
    }
    (saved, overlay, typed)
}
