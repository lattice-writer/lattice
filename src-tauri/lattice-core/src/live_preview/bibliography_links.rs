//! Bibliographies above the project (`\\bibliography{../refs}`). rtex runs
//! BibTeX and Biber in a copy of the project inside its build folder, and
//! neither searches for a name that starts `../`, so there it points beside the
//! copy. A link at that place leads to the file a build reads.

use crate::project::bibliographies_above;
use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

/// The copies of the project rtex 0.0.12 compiles in, under its build folder.
const COPIES: [&str; 3] = ["src", "bg/src-body-0", "bg/src-body-1"];

/// Where rtex's build folder sits inside the document's own folder, so that a
/// name climbing above a copy still lands among this document's files.
pub(super) const NESTED: &str = "rtex/run";

/// The files outside the project that `main` names as its bibliographies.
fn named(root: &Path, main: &Path) -> Vec<(String, PathBuf)> {
    let Ok(root) = fs::canonicalize(root) else { return Vec::new() };
    let folder = root.join(main.parent().unwrap_or(Path::new("")));
    bibliographies_above(&root, &main.to_string_lossy())
        .into_iter()
        .map(|name| {
            let file = folded(&folder.join(&name));
            (name, file)
        })
        .collect()
}

/// Those of them that are there to read.
pub(super) fn present(root: &Path, main: &Path) -> BTreeSet<PathBuf> {
    named(root, main).into_iter().map(|(_, file)| file).filter(|file| file.is_file()).collect()
}

/// Link each one where rtex's BibTeX will look for it, before rtex starts.
/// Returns whether the document names any.
pub(super) fn link(build_dir: &Path, root: &Path, main: &Path) -> bool {
    let named = named(root, main);
    // The document's own folder: nothing is written above it.
    let Some(own) = build_dir.ancestors().nth(Path::new(NESTED).components().count()) else {
        return !named.is_empty();
    };
    let folder = main.parent().unwrap_or(Path::new(""));
    for (name, file) in &named {
        for copy in COPIES {
            let copy = build_dir.join(copy);
            let place = folded(&copy.join(folder).join(name));
            // rtex fills its copies itself, and replaces what it finds there.
            if !place.starts_with(own) || place.starts_with(&copy) {
                log::warn!(target: "lattice::live-preview", "Cannot reach the bibliography {name}");
                continue;
            }
            if let Err(error) = replace_link(file, &place) {
                log::warn!(target: "lattice::live-preview", "Cannot link the bibliography {name}: {error}");
            }
        }
    }
    !named.is_empty()
}

/// `path` with `.` and `..` folded in.
fn folded(path: &Path) -> PathBuf {
    let mut folded = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => {
                folded.pop();
            }
            Component::CurDir => {}
            other => folded.push(other),
        }
    }
    folded
}

/// Make `place` a link to `file`, replacing an earlier link but no real file.
fn replace_link(file: &Path, place: &Path) -> io::Result<()> {
    if fs::symlink_metadata(place).is_ok_and(|metadata| metadata.is_symlink()) {
        fs::remove_file(place)?;
    }
    if let Some(parent) = place.parent() {
        fs::create_dir_all(parent)?;
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(file, place)
    }
    // rtex is only installed on macOS.
    #[cfg(not(unix))]
    {
        let _ = file;
        Err(io::ErrorKind::Unsupported.into())
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    /// `\\bibliography{../refs}` must show citations, not `[?]`: each of rtex's
    /// copies finds the file a build reads, on the first open and the next.
    #[test]
    fn a_bibliography_above_the_project_is_found_from_each_copy() {
        let folder = TempDir::new("live-preview-above");
        folder.write("thesis/refs.bib", "@book{knuth}");
        folder.write("thesis/paper/main.tex", "\\bibliography{../refs}\n");
        folder.write("thesis/paper/cv/sop.tex", "\\addbibresource{../../refs.bib}\n");
        let build = TempDir::new("live-preview-above-build");
        for (main, name) in [("main.tex", "../refs.bib"), ("cv/sop.tex", "../../refs.bib")] {
            let run = build.join(main).join(NESTED);
            let main = Path::new(main);
            for _open in 0..2 {
                assert!(link(&run, &folder.join("thesis/paper"), main));
                for copy in COPIES {
                    let cwd = run.join(copy).join(main.parent().unwrap());
                    fs::create_dir_all(&cwd).unwrap();
                    assert_eq!(fs::read_to_string(cwd.join(name)).unwrap(), "@book{knuth}");
                }
            }
        }
    }

    /// So must a citation whose `\\bibliography` sits in an `\\input` file that
    /// is itself outside the project.
    #[test]
    fn a_bibliography_named_by_an_input_outside_the_project_is_found() {
        let folder = TempDir::new("live-preview-outside-input");
        folder.write("thesis/paper/main.tex", "\\input{../shared/back}\n");
        folder.write("thesis/shared/back.tex", "\\input{../shared/refs}\n");
        folder.write("thesis/shared/refs.tex", "\\bibliography{../refs}\n");
        folder.write("thesis/refs.bib", "@book{knuth}");
        let found = present(&folder.join("thesis/paper"), Path::new("main.tex"));
        assert_eq!(
            found,
            BTreeSet::from([fs::canonicalize(folder.join("thesis/refs.bib")).unwrap()])
        );
    }

    /// A name that climbs out of the document's build folder writes nothing.
    #[test]
    fn nothing_is_linked_above_the_documents_build_folder() {
        let folder = TempDir::new("live-preview-far");
        folder.write("a/b/c/d/paper/main.tex", "\\bibliography{../../../../../refs}\n");
        let build = TempDir::new("live-preview-far-build");
        link(&build.join("key").join(NESTED), &folder.join("a/b/c/d/paper"), Path::new("main.tex"));
        assert!(!build.join("refs.bib").exists());
        assert!(fs::symlink_metadata(build.join("refs.bib")).is_err());
    }
}
