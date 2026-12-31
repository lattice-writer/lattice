use super::*;
use crate::test_support::TempDir;
use std::time::{Duration, UNIX_EPOCH};

/// What rtex 0.0.12 recorded for [`project`] (its `tex` identity left out,
/// which only rtex reads).
const MANIFEST: &str = include_str!("manifest.json");

const MAIN: &str = r"\documentclass{article}
\usepackage{graphicx}
\begin{document}
\section{One}
The first paragraph, AFTER AN OUTSIDE EDIT.
\input{chapter}
\includegraphics[width=2cm]{figures/a}
\bibliographystyle{plain}
See \cite{knuth}.
\bibliography{refs}
\end{document}
";
const CHAPTER: &str = "A chapter paragraph.\n";
const BIB: &str =
    "@book{knuth, author={Donald Knuth}, title={The TeXbook}, publisher={AW}, year={1984}}\n";
const FIGURE_MTIME: u64 = 1_798_739_661_609_390_800;
const BIB_MTIME: u64 = 1_798_739_661_540_325_800;

fn set_mtime(path: &Path, nanos: u64) {
    let file = fs::File::options().write(true).open(path).unwrap();
    file.set_modified(UNIX_EPOCH + Duration::from_nanos(nanos)).unwrap();
}

/// A project and the build folder holding the layout saved from it.
fn project() -> (TempDir, TempDir) {
    let root = TempDir::new("saved-layout-project");
    root.write("main.tex", MAIN);
    root.write("chapter.tex", CHAPTER);
    set_mtime(&root.write("figures/a.pdf", [0; 12160]), FIGURE_MTIME);
    set_mtime(&root.write("refs.bib", BIB), BIB_MTIME);
    let build = TempDir::new("saved-layout-build");
    save(&build, &root, |_| {});
    (root, build)
}

fn save(build: &Path, root: &Path, change: impl FnOnce(&mut serde_json::Value)) {
    let mut manifest: serde_json::Value = serde_json::from_str(MANIFEST).unwrap();
    manifest["project_root"] = serde_json::json!(fs::canonicalize(root).unwrap());
    change(&mut manifest);
    let restore = build.join("bg/restore");
    fs::create_dir_all(restore.join("l-1/src")).unwrap();
    fs::write(restore.join("current.json"), r#"{"dir":"l-1"}"#).unwrap();
    fs::write(restore.join("l-1/manifest.json"), manifest.to_string()).unwrap();
    fs::write(restore.join("l-1/src/main.tex"), MAIN).unwrap();
}

fn kept(root: &Path, build: &Path) -> bool {
    discard_outdated(build, root).unwrap();
    build.join("bg/restore").exists()
}

type Change = (&'static str, fn(&Path));

/// What a writer, or anything else outside the app, does to a project.
const WRITER: [Change; 8] = [
    ("edits the main file", |root| fs::write(root.join("main.tex"), "Rewritten.\n").unwrap()),
    ("deletes a chapter", |root| fs::remove_file(root.join("chapter.tex")).unwrap()),
    ("redraws a figure at another size", |root| {
        fs::write(root.join("figures/a.pdf"), [0; 99]).unwrap();
    }),
    ("redraws a figure at the same size", |root| {
        set_mtime(&root.join("figures/a.pdf"), FIGURE_MTIME + 1_000_000_000);
    }),
    ("deletes the bibliography", |root| fs::remove_file(root.join("refs.bib")).unwrap()),
    ("adds a figure", |root| fs::write(root.join("figures/b.png"), "png").unwrap()),
    ("adds a chapter", |root| fs::write(root.join("new.tex"), "New.\n").unwrap()),
    ("adds another document's PDF", |root| fs::write(root.join("other.pdf"), "%PDF").unwrap()),
];

/// What a build, or an app, writes without changing what the document says.
const BUILD: [Change; 6] = [
    ("writes the main document's aux and log", |root| {
        fs::write(root.join("main.aux"), "\\relax").unwrap();
        fs::write(root.join("main.log"), "log").unwrap();
    }),
    ("writes a chapter's aux", |root| fs::write(root.join("chapter.aux"), "\\relax").unwrap()),
    ("writes the PDF and its SyncTeX map", |root| {
        fs::write(root.join("main.pdf"), "%PDF").unwrap();
        fs::write(root.join("main.synctex.gz"), "map").unwrap();
    }),
    ("writes the main bibliography", |root| fs::write(root.join("main.bbl"), "bbl").unwrap()),
    ("builds into the hidden folder", |root| {
        fs::create_dir_all(root.join(".research/build")).unwrap();
        fs::write(root.join(".research/build/main.pdf"), "%PDF").unwrap();
    }),
    ("saves a file unchanged", |root| fs::write(root.join("chapter.tex"), CHAPTER).unwrap()),
];

/// The rule, on every set of up to two of the changes above: the saved layout
/// stays exactly when none of them is the writer's. rtex 0.0.12 shows a layout
/// saved before an edit made outside the app.
#[test]
fn a_saved_layout_stays_only_while_the_project_is_what_it_was_typeset_from() {
    let changes: Vec<(Change, bool)> = WRITER
        .into_iter()
        .map(|change| (change, true))
        .chain(BUILD.into_iter().map(|change| (change, false)))
        .collect();
    for first in 0..=changes.len() {
        for second in first..=changes.len() {
            // `changes.len()` stands for no change.
            let picked: Vec<_> =
                [first, second].into_iter().filter_map(|index| changes.get(index)).collect();
            if first == second && picked.len() == 2 {
                continue;
            }
            let (root, build) = project();
            // Deleting comes after writing, so a pair never undoes itself.
            let mut ordered = picked.clone();
            ordered.sort_by_key(|((name, _), _)| name.starts_with("deletes"));
            for ((_, apply), _) in &ordered {
                apply(&root);
            }
            let names: Vec<_> = picked.iter().map(|((name, _), _)| name).collect();
            let outdated = picked.iter().any(|(_, writer)| *writer);
            assert_eq!(kept(&root, &build), !outdated, "{names:?}");
        }
    }
}

type ManifestEdit = fn(&mut serde_json::Value);

#[test]
fn a_save_that_cannot_be_checked_is_discarded() {
    let unreadable: [(&str, ManifestEdit); 3] = [
        ("another format", |m| m["format"] = 2.into()),
        ("inputs rtex could not record", |m| m["inputs"]["complete"] = false.into()),
        ("no file digests", |m| {
            m.as_object_mut().unwrap().remove("files");
        }),
    ];
    for (why, change) in unreadable {
        let (root, build) = project();
        save(&build, &root, change);
        assert!(!kept(&root, &build), "{why}");
    }
}

/// As rtex 0.0.12 recorded a 314-page document it saved while latexmk ran.
#[test]
fn a_save_made_while_a_build_ran_is_still_shown() {
    let (root, build) = project();
    save(&build, &root, |m| {
        m["inputs"]["files"]["main.synctex(busy)"] =
            serde_json::json!([933888, 1798757841107523178_i64]);
    });
    assert!(kept(&root, &build));
}

#[cfg(unix)]
#[test]
fn a_project_with_a_link_keeps_no_saved_layout() {
    let (root, build) = project();
    std::os::unix::fs::symlink(root.join("figures"), root.join("linked")).unwrap();
    assert!(!kept(&root, &build));
}

#[test]
fn cleaning_a_project_deletes_its_saved_layouts_and_no_other_projects() {
    let builds = TempDir::new("saved-layout-builds");
    let (mine, _) = project();
    let (theirs, _) = project();
    for (folder, root) in [("a", &mine), ("b", &mine), ("c", &theirs)] {
        save(&builds.join(folder), root, |_| {});
        builds.write(&format!("{folder}/bg/pass-0/main.aux"), "\\relax");
    }
    discard_in(&builds, &mine).unwrap();
    let left = ["a", "b", "c"].map(|folder| builds.join(folder).join("bg/restore").exists());
    assert_eq!(left, [false, false, true]);
    // The rest of the build folder, which a running preview reads, stays.
    assert!(builds.join("a/bg/pass-0/main.aux").exists());
}
