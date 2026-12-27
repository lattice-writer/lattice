//! A build's Typst pass: the compile in the helper Typst support installs.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use lattice_core::{latex::BuildResult, typst_wire::Reply};
use lattice_i18n::t;

/// Compile `document` with the helper at `binary`; `needs_typst` is set when
/// there is none, or none this build can talk to.
pub(super) fn compile(
    binary: Option<&PathBuf>,
    root: &Path,
    document: &str,
    overlay: &HashMap<String, String>,
    one_off: bool,
    needs_typst: &mut bool,
) -> BuildResult {
    match binary {
        Some(binary) => crate::typst::helper::build(binary, root, document, overlay, one_off)
            .unwrap_or_else(|failure| {
                // A helper from before this version's wire protocol:
                // download this version's again.
                *needs_typst = failure.outdated;
                Reply::failed(failure.message).into_build(root, document, one_off)
            }),
        None => {
            *needs_typst = true;
            Reply::failed(t!("Typst support isn’t installed").to_string())
                .into_build(root, document, one_off)
        }
    }
}
