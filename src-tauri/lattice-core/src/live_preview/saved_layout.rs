//! The layout rtex saves in `<build>/bg/restore/`: its pages and a copy of the
//! text they were typeset from. rtex shows it at the next open even after the
//! project has changed (it withholds it only for another preamble, engine, TeX
//! installation or settings), so Lattice deletes one that no longer matches the
//! files on disk before rtex starts, and every one of a project's when its
//! build files are cleaned.

use super::bibliography_links::NESTED;
use super::home;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// rtex's `RESTORE_FORMAT`. A save in another format cannot be checked here,
/// so it is deleted rather than shown.
const FORMAT: u32 = 1;

/// Where rtex stops recording a project's files (`INPUT_WALK_CAP`).
const FILE_CAP: usize = 10_000;

/// What TeX and latexmk write beside a document. A build after the save
/// rewrites them, which says nothing about what the writer changed.
const GENERATED: [&str; 19] = [
    ".aux",
    ".log",
    ".fls",
    ".fdb_latexmk",
    ".synctex",
    ".synctex.gz",
    ".toc",
    ".lof",
    ".lot",
    ".out",
    ".blg",
    ".bcf",
    ".run.xml",
    ".nav",
    ".snm",
    ".vrb",
    ".idx",
    ".ilg",
    ".ind",
];

/// A file's size and modification time in nanoseconds, as rtex records it.
type Stat = (u64, i64);

/// The fields of rtex's `manifest.json` that say what a save was made from.
#[derive(Deserialize)]
struct Manifest {
    format: u32,
    project_root: PathBuf,
    main: String,
    /// The SHA-256 of each `.tex` text the layout typeset, by relative path.
    files: BTreeMap<String, String>,
    /// The project's other files.
    inputs: Inputs,
}

#[derive(Deserialize)]
struct Inputs {
    /// False when rtex could not record them all (a link, a file outside the
    /// project, too many files).
    complete: bool,
    files: BTreeMap<String, Stat>,
}

fn folder(build_dir: &Path) -> PathBuf {
    build_dir.join("bg").join("restore")
}

fn manifest(restore: &Path) -> Option<Manifest> {
    #[derive(Deserialize)]
    struct Current {
        dir: String,
    }
    let current: Current =
        serde_json::from_slice(&fs::read(restore.join("current.json")).ok()?).ok()?;
    let manifest = fs::read(restore.join(current.dir).join("manifest.json")).ok()?;
    serde_json::from_slice::<Manifest>(&manifest).ok().filter(|m| m.format == FORMAT)
}

/// Delete the saved layout in `build_dir` unless every file of the project at
/// `root` is still what it was typeset from. An error means an outdated one is
/// still there.
pub(super) fn discard_outdated(build_dir: &Path, root: &Path) -> io::Result<()> {
    let restore = folder(build_dir);
    if !restore.exists() || manifest(&restore).is_some_and(|saved| unchanged(&saved, root)) {
        return Ok(());
    }
    fs::remove_dir_all(restore)
}

fn unchanged(saved: &Manifest, root: &Path) -> bool {
    let texts = saved.files.iter().all(|(path, digest)| {
        fs::read(root.join(path)).is_ok_and(|text| crate::util::sha256_hex(text) == *digest)
    });
    if !texts || !saved.inputs.complete {
        return false;
    }
    let mut recorded = saved.inputs.files.clone();
    recorded.retain(|path, _| !generated(path, &saved.main));
    let mut present = BTreeMap::new();
    walk(root, "", saved, &mut present).is_some() && present == recorded
}

/// Whether a build writes `path`, so a change to it is not the writer's.
fn generated(path: &str, main: &str) -> bool {
    // SyncTeX is written as `name.synctex(busy)` and renamed when TeX ends; rtex
    // records that name when it saves while a build runs.
    let path = path.strip_suffix("(busy)").unwrap_or(path);
    let stem = main.strip_suffix(".tex").unwrap_or(main);
    GENERATED.iter().any(|extension| path.ends_with(extension))
        // Another document's PDF or bibliography may be one this one includes.
        || [".pdf", ".bbl"].iter().any(|extension| path.strip_suffix(extension) == Some(stem))
}

/// Collect the files rtex records as a save's other inputs: all but hidden
/// ones and the texts. `None` when they cannot all be told.
fn walk(
    directory: &Path, prefix: &str, saved: &Manifest, found: &mut BTreeMap<String, Stat>,
) -> Option<()> {
    for entry in fs::read_dir(directory).ok()? {
        let entry = entry.ok()?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let path = format!("{prefix}{name}");
        let metadata = fs::symlink_metadata(entry.path()).ok()?;
        if metadata.is_symlink() {
            return None;
        }
        if metadata.is_dir() {
            walk(&entry.path(), &format!("{path}/"), saved, found)?;
        } else if !saved.files.contains_key(&path) && !generated(&path, &saved.main) {
            if found.len() == FILE_CAP {
                return None;
            }
            found.insert(path, stat(&metadata));
        }
    }
    Some(())
}

fn stat(metadata: &fs::Metadata) -> Stat {
    let modified = metadata.modified().ok().map_or(0, |time| {
        match time.duration_since(std::time::UNIX_EPOCH) {
            Ok(after) => after.as_nanos() as i64,
            Err(before) => -(before.duration().as_nanos() as i64),
        }
    });
    (metadata.len(), modified)
}

/// Delete the saved layout, and the copy of the text in it, of every document
/// of the project at `root`.
pub fn discard_saved_layouts(root: &Path) -> Result<(), String> {
    match home() {
        Some(home) => discard_in(&home.join("builds"), root)
            .map_err(|error| format!("Could not delete the live preview's saved layout: {error}")),
        None => Ok(()),
    }
}

fn discard_in(builds: &Path, root: &Path) -> io::Result<()> {
    let entries = match fs::read_dir(builds) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    // rtex records the canonical root; the caller may name it through a link.
    let root = fs::canonicalize(root)?;
    for entry in entries {
        let document = entry?.path();
        // Builds from before rtex's folder was nested kept the layout higher up.
        for restore in [folder(&document), folder(&document.join(NESTED))] {
            let its_own = manifest(&restore).is_some_and(|saved| {
                fs::canonicalize(saved.project_root).is_ok_and(|it| it == root)
            });
            if its_own {
                fs::remove_dir_all(restore)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
