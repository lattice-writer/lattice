//! What the Markdown page keeps beside a file, never in it: the tables' sizes
//! and the folded list items (`table_widths.rs`, `list_folds.rs`). The owner
//! gives each back in `doc:open` and keeps what the page hands over.

use std::path::Path;

use serde_json::Value;

use super::{list_folds, table_widths};

/// Add the file's saved tables (`tableWidths`) and folds (`listFolds`) to `doc:open`.
pub(crate) fn fill_open(payload: &mut Value, root: &Path, file: &str) {
    payload["tableWidths"] = table_widths::page_widths(root, file);
    payload["listFolds"] = list_folds::page_folds(root, file);
    payload["listZoom"] = list_folds::page_zoom(root, file);
}

/// The page's `md:table-widths` or `md:list-folds`, kept as handed over.
pub(crate) fn changed(kind: &str, root: &Path, file: &str, payload: &Value, cx: &mut gpui::App) {
    match kind {
        "md:table-widths" => table_widths::page_changed(root, file, payload, cx),
        _ => list_folds::page_changed(root, file, payload, cx),
    }
}
