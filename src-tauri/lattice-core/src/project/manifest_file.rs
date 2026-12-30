//! Reading and writing `.research/project.json`. Its `trusted` is only a
//! request: what a project may do is this computer's answer (`shell_escape`).

use super::manifest::{write_pretty_json, MANIFEST_PATH};
use crate::models::ProjectManifest;
use crate::util::err;
use std::fs;
use std::path::Path;

/// The manifest, with `trusted` as this computer answered it.
pub fn read_manifest(root: &Path) -> Result<ProjectManifest, String> {
    let mut manifest = read_manifest_as_written(root)?;
    manifest.trusted = super::shell_escape::allowed(root, &manifest);
    Ok(manifest)
}

pub(super) fn read_manifest_as_written(root: &Path) -> Result<ProjectManifest, String> {
    serde_json::from_str(&fs::read_to_string(root.join(MANIFEST_PATH)).map_err(err)?).map_err(err)
}

/// `trusted` stays as the file has it: the one in memory is this computer's
/// answer, which must not travel with the folder.
pub fn write_manifest(root: &Path, manifest: &ProjectManifest) -> Result<(), String> {
    let mut written = manifest.clone();
    written.trusted = read_manifest_as_written(root).is_ok_and(|current| current.trusted);
    write_pretty_json(&root.join(MANIFEST_PATH), &written)
}

/// [`write_manifest`] that also withdraws the file's request, which other
/// computers read.
pub(super) fn write_manifest_without_request(
    root: &Path, manifest: &ProjectManifest,
) -> Result<(), String> {
    let written = ProjectManifest { trusted: false, ..manifest.clone() };
    write_pretty_json(&root.join(MANIFEST_PATH), &written)
}
