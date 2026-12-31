//! Removing a document's intermediate files before a build that must not read
//! them: the other layout's, and those of a build that was cut short.

use super::{active, clean_layout, ActiveBuild};
use crate::latex::arxiv;
use crate::latex::aux_files::{self, AuxFiles};
use crate::wide_event;
use std::fs;
use std::path::{Path, PathBuf};

/// Before a build of `document`: if the last one was cut short, remove what
/// it left, then note this one as under way; the returned path is the note,
/// for [`finished`]. TeX killed while writing leaves an `.aux` or `.toc` cut
/// mid-command, and with stop on first error every later run halts on it
/// before it can write it again.
///
/// The note is written ahead because Lattice quitting mid-build leaves no
/// chance to write one. It records interruption, not failure: a LaTeX error
/// closes TeX's files whole, and latexmk's state is what the next build and
/// an unchanged failure go on from.
///
/// `None` while another build of the project is under way, whose files and
/// note these are, and when latexmk could not clean: the note then stays for
/// the next build.
pub(super) fn begin(root: &Path, document: &str, running: &ActiveBuild) -> Option<PathBuf> {
    if !active::is_only_build(running) {
        return None;
    }
    // In `.research/` whatever the layout: the watcher, sync and export skip it.
    let note = aux_files::in_layout(root, document, "unfinished", AuxFiles::Hidden);
    if note.is_file() {
        wide_event::record("unfinished_build_discarded", true);
        for layout in [AuxFiles::Beside, AuxFiles::Hidden] {
            if aux_files::has_build(root, document, layout)
                && !discard(root, document, layout, running)
            {
                return None;
            }
        }
    }
    if note.parent().is_some_and(|folder| fs::create_dir_all(folder).is_ok()) {
        let _ = fs::write(&note, "");
    }
    Some(note)
}

/// The build ran to its own end. A stopped one keeps its note.
pub(super) fn finished(note: Option<PathBuf>, running: &ActiveBuild) {
    if let Some(note) = note.filter(|_| !active::was_stopped(running)) {
        let _ = fs::remove_file(note);
    }
}

/// Before a build of `document` in `layout`: remove what a build in the
/// other layout left, so its `.log` or SyncTeX map is never read as this
/// build's (`aux_files`). latexmk's state goes with it, so this build
/// typesets in full, once.
///
/// The other layout's SyncTeX map goes even when nothing else of that build
/// is left: latexmk's clean keeps it, as a final output, and readers would
/// take it for this build's. So does the hidden folder's bibliography, which
/// that clean keeps too and which only a build put there.
pub(super) fn retire_other_layout(
    root: &Path, document: &str, layout: AuxFiles, running: &ActiveBuild,
) {
    let other = aux_files::other(layout);
    aux_files::remove_synctex_in(root, document, other);
    if other == AuxFiles::Hidden {
        remove_bibliography(root, document, other);
    }
    if !aux_files::has_build(root, document, other) {
        return;
    }
    wide_event::record("aux_files_moved", true);
    discard(root, document, other, running);
}

/// latexmk's clean of `document` in `layout`, and the two kinds of file it
/// leaves behind: each `\include`d chapter's `.aux`, which the recorder
/// names, and the bibliography BibTeX or biber made beside the document,
/// which its `.blg` there shows. A `.bbl` with no `.blg` there is the
/// writer's own, as in a paper downloaded from arXiv, and stays. False when
/// latexmk could not clean.
fn discard(root: &Path, document: &str, layout: AuxFiles, running: &ActiveBuild) -> bool {
    let recorder = aux_files::in_layout(root, document, "fls", layout);
    let written = arxiv::written_by_recorder(root, &recorder);
    let bibliography = aux_files::in_layout(root, document, "blg", layout).is_file();
    let cleaned = clean_layout(root, document, layout, running).is_ok();
    for chapter in written.iter().filter(|path| path.ends_with(".aux")) {
        let _ = fs::remove_file(root.join(chapter));
    }
    if bibliography {
        remove_bibliography(root, document, layout);
    }
    cleaned
}

fn remove_bibliography(root: &Path, document: &str, layout: AuxFiles) {
    for extension in ["bbl", "blg"] {
        let _ = fs::remove_file(aux_files::in_layout(root, document, extension, layout));
    }
}

#[cfg(test)]
mod tests {
    use super::super::{abort, BuildSession};
    use super::*;
    use crate::test_support::TempDir;

    #[derive(Debug, Clone, Copy, PartialEq)]
    enum End {
        Ran,
        Stopped,
        Quit,
    }

    /// The order rule behind #2162's fix, over every run of four builds: a build's files
    /// are removed exactly when the build before it was cut short, and never
    /// while another build is under way.
    #[test]
    #[ignore = "requires latexmk"]
    fn only_a_build_cut_short_has_its_files_removed_before_the_next() {
        let ends = [End::Ran, End::Stopped, End::Quit];
        for case in 0..3_usize.pow(4) {
            let order: Vec<End> = (0..4).map(|build| ends[case / 3_usize.pow(build) % 3]).collect();
            let root = TempDir::new("latex-cut-short");
            root.write("main.tex", "");
            let mut last = End::Ran;
            for end in &order {
                let aux = root.write("main.aux", "\\relax\n");
                let bbl = root.write("main.bbl", "the writer's own");
                // A new handle each time, as after Lattice starts again.
                let running = ActiveBuild::default();
                let session = BuildSession::open(&running);
                let note = begin(&root, "main.tex", &running);
                assert_eq!(aux.exists(), last == End::Ran, "{order:?}");
                assert!(bbl.exists(), "{order:?}");

                root.write("main.aux", "\\relax\n");
                let overlapping = BuildSession::open(&running);
                assert_eq!(begin(&root, "main.tex", &running), None, "{order:?}");
                assert!(aux.exists(), "{order:?}");
                drop(overlapping);

                if *end == End::Stopped {
                    abort(&running).unwrap();
                }
                if *end != End::Quit {
                    finished(note, &running);
                }
                drop(session);
                last = *end;
            }
        }
    }

    /// latexmk cleans nothing for a document it cannot read.
    #[test]
    #[ignore = "requires latexmk"]
    fn a_clean_that_fails_is_tried_again_by_the_next_build() {
        let root = TempDir::new("latex-clean-fails");
        root.write("main.aux", "\\relax\n");
        let note = root.write(".research/build/main.unfinished", "");
        let running = ActiveBuild::default();
        let _session = BuildSession::open(&running);
        finished(begin(&root, "main.tex", &running), &running);
        assert!(note.is_file());
    }
}
