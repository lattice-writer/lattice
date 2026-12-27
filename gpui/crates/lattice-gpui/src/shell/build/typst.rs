//! A build's Typst pass: the compile in the helper Typst support installs.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use lattice_core::{
    latex::{BuildResult, ScrollMap},
    typst_wire::Reply,
};
use lattice_i18n::t;

/// Compile `document` with the helper at `binary`, with the table to scroll
/// by when it wrote the PDF; `needs_typst` is set when there is no helper, or
/// none this build can talk to.
pub(super) fn compile(
    binary: Option<&PathBuf>,
    root: &Path,
    document: &str,
    overlay: &HashMap<String, String>,
    one_off: bool,
    needs_typst: &mut bool,
) -> (BuildResult, Option<ScrollMap>) {
    let failed = |message: String| {
        let result = Reply::failed(message).into_build(root, document, one_off);
        (result, None)
    };
    match binary {
        Some(binary) => crate::typst::helper::build(binary, root, document, overlay, one_off)
            .unwrap_or_else(|failure| {
                // A helper from before this version's wire protocol:
                // download this version's again.
                *needs_typst = failure.outdated;
                failed(failure.message)
            }),
        None => {
            *needs_typst = true;
            failed(t!("Typst support isn’t installed").to_string())
        }
    }
}
