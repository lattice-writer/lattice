//! A build's Typst pass: the compile in the helper Typst support installs.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use lattice_core::{
    latex::{BuildResult, ScrollMap},
    project::is_typst_path,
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

/// Whether a build that left a PDF replaces the table held for it, with its
/// own or with none. A restated LaTeX failure leaves the PDF before it, which
/// keeps its table. Typst writes a PDF only when it succeeds, whatever
/// `rewritten` says of a file that had no fingerprint before the build.
pub(super) fn replaces_table(document: &str, success: bool, rewritten: bool) -> bool {
    success || (rewritten && !is_typst_path(document))
}

#[cfg(test)]
mod tests {
    use super::replaces_table;

    /// The approved plan keeps the last table through a failed compile, and a
    /// table answers only for the compile that wrote its PDF.
    #[test]
    fn a_typst_table_outlives_a_failed_compile_and_not_a_new_one() {
        // Written again with the same bytes, and no table came with it.
        assert!(replaces_table("book.typ", true, false));
        // Failed, over a PDF the build had not fingerprinted.
        assert!(!replaces_table("book.typ", false, true));
        // LaTeX writes a PDF past its errors.
        assert!(replaces_table("paper.tex", false, true));
        assert!(!replaces_table("paper.tex", false, false));
    }
}
