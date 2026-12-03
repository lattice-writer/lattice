//! The copies a conflict sets aside: their names, where they are kept, and
//! putting one back.

use super::{disk_path, validate_inventory_path, write_local_file};
use std::fs;
use std::path::Path;

/// A file this app set aside during a conflict, by the name it gave it.
///
/// Shared with the project module, which must never choose one of these as the
/// document to compile — they are byte-identical to the real file at the
/// moment they are made, so the mistake is invisible until an edit goes
/// missing from the PDF.
pub fn is_conflict_copy(file_name: &str) -> bool {
    file_name.contains(" (local conflict ")
}

/// Where the side a conflict took off a path is kept: never beside the file,
/// where it would join the project (a second `main.tex` in the tree, a
/// second PDF the build might pick), but in Lattice's own folder, which never
/// syncs. Grouped by the minute, each under its project path; a second
/// conflict in the same minute takes the first free numbered folder
/// (`… 2`), since writing over an earlier copy would lose it.
pub(in crate::overleaf) const SET_ASIDE_DIR: &str = ".research/overleaf-conflicts";

pub(in crate::overleaf) fn set_aside_path(
    path: &str, stamp: &str, taken: impl Fn(&str) -> bool,
) -> String {
    let at = |label: &str| format!("{SET_ASIDE_DIR}/{label}/{path}");
    let first = at(stamp);
    if !taken(&first) {
        return first;
    }
    (2..).map(|n| at(&format!("{stamp} {n}"))).find(|name| !taken(name)).unwrap_or(first)
}

/// Keep `bytes` at `at` (a [`set_aside_path`]), out of the versions timeline
/// as the base copies are.
pub(in crate::overleaf) fn write_set_aside(
    root: &Path, at: &str, bytes: &[u8],
) -> Result<(), String> {
    write_local_file(root, at, bytes)?;
    write_local_file(root, &format!("{SET_ASIDE_DIR}/.gitignore"), b"*\n")
}

/// Put the copy a conflict set aside (`set_aside`, as the sync reported it)
/// back on `path`. The next sync sends it up as the local edit it then is.
pub fn restore_set_aside(root: &Path, set_aside: &str, path: &str) -> Result<(), String> {
    validate_inventory_path(path)?;
    validate_inventory_path(set_aside)?;
    let kept_for = set_aside.strip_prefix(SET_ASIDE_DIR).and_then(|rest| rest.strip_prefix('/'));
    let names_path =
        kept_for.and_then(|rest| rest.split_once('/')).is_some_and(|(_, kept)| kept == path);
    if !names_path {
        return Err(format!("{set_aside} is not a copy Overleaf sync set aside for {path}."));
    }
    let bytes = fs::read(disk_path(root, set_aside))
        .map_err(|e| format!("Could not read the copy set aside for {path}: {e}"))?;
    write_local_file(root, path, &bytes)
}
