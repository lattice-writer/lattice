//! Build current document (lattice#1425): the .tex in front, compiled once
//! as its own root while the project's main document stays as the writer set
//! it, for a supplement or a rebuttal beside a paper. lattice-core records it
//! as a one-off root (BuildTarget::Current), as it does a standalone figure:
//! its PDF takes the live tab, the main document's moves to a tab of its own,
//! and the next Build, or a save's build, compiles the main document again.

use std::collections::VecDeque;

use gpui::{App, Context, Window};
use language::Bias;
use lattice_core::latex::BuildTarget;
use lattice_core::project::{declares_document_class, is_typst_path};
use lattice_i18n::{n, t, tr};

use super::BuildRequest;
use crate::{
    editor_panel::EditorPanel,
    notices,
    shell::{BuildCurrentDocument, Shell},
};

const NO_LATEX_FILE: &str = n!("Open a .tex file to build it on its own.");
const TYPST_FILE: &str = n!("A Typst file builds with Build.");
const NO_DOCUMENT_CLASS: &str = n!(
    "This file has no \\documentclass of its own, so it builds only as part of the main document."
);

/// How far into a file the check looks for \documentclass. A root declares
/// it ahead of \begin{document}, after at most comments and
/// \RequirePackage, and the ⋯ menu that asks is built each time the strip
/// draws, typing included, so a long chapter is never copied whole for it.
const HEAD_BYTES: usize = 16 * 1024;

/// [`blocker`] for the file in `editor`, as it is on screen.
pub(crate) fn editor_blocker(editor: &EditorPanel, cx: &App) -> Option<&'static str> {
    let snapshot = editor.buffer_snapshot(cx);
    let end = snapshot.clip_offset(HEAD_BYTES.min(snapshot.len()), Bias::Left);
    let head: String = snapshot.text_for_range(0..end).collect();
    blocker(editor.relative(), &head)
}

/// Why Build current document can't build `path` holding `text`, or `None`
/// when it can: a `.tex` that declares its own \documentclass outside
/// comments, as lattice-core checks the file on disk once it is saved.
fn blocker(path: &str, text: &str) -> Option<&'static str> {
    if is_typst_path(path) {
        return Some(TYPST_FILE);
    }
    if !path.to_ascii_lowercase().ends_with(".tex") {
        return Some(NO_LATEX_FILE);
    }
    (!declares_document_class(text)).then_some(NO_DOCUMENT_CLASS)
}

/// The one-off builds waiting for their turn. A diagnostic's retry keeps its
/// place whatever else is asked for; a newer Build or Build current document
/// replaces only Build current document's earlier ask.
#[derive(Default)]
pub(in crate::shell) struct OnceBuilds {
    pub(in crate::shell) current: Option<String>,
    /// `current` rebuilds what a permission was given for, so it typesets
    /// even with nothing changed.
    forced: bool,
    retries: VecDeque<(String, u64)>,
}

impl OnceBuilds {
    pub(in crate::shell) fn ask(&mut self, document: &str, forced: bool) {
        self.current = Some(document.to_string());
        self.forced = forced;
    }

    /// Build `document` again under the engine just chosen for it, or undone,
    /// as named by `change`. A newer ask of the same document replaces it.
    pub(in crate::shell) fn retry(&mut self, document: &str, change: u64) {
        match self
            .retries
            .iter_mut()
            .find(|(queued, _)| queued == document)
        {
            Some(queued) => queued.1 = change,
            None => self.retries.push_back((document.to_string(), change)),
        }
    }

    /// The next document to build, with the change a retry is of, passing over
    /// each retry whose change no longer `holds`: the file or the choice it was
    /// asked for is gone.
    pub(in crate::shell) fn take(
        &mut self,
        holds: impl Fn(&str, u64) -> bool,
    ) -> Option<(String, Option<u64>)> {
        while let Some((document, change)) = self.retries.pop_front() {
            if holds(&document, change) {
                return Some((document, Some(change)));
            }
        }
        self.current.take().map(|document| (document, None))
    }

    pub(in crate::shell) fn is_empty(&self) -> bool {
        self.retries.is_empty() && self.current.is_none()
    }
}

impl Shell {
    /// The file Build current document compiles: the editor in front, as it
    /// is on screen (the build saves it first), or why it can't.
    pub(crate) fn current_document(&self, cx: &App) -> Result<String, &'static str> {
        let editor = self.active_editor().ok_or(NO_LATEX_FILE)?;
        let editor = editor.read(cx);
        match editor_blocker(editor, cx) {
            Some(reason) => Err(reason),
            None => Ok(editor.relative().to_string()),
        }
    }

    /// The document a `once` build compiles, with the change a retry is of;
    /// `Some(None)` for any other. `None` when every retry it was for is of a file or choice since gone,
    /// with whatever waits behind it started instead.
    pub(super) fn take_once(
        &mut self,
        request: &mut BuildRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Option<(String, Option<u64>)>> {
        if !request.once {
            return Some(None);
        }
        let root = self.root(cx)?;
        let document = self.build_once.take(|document, change| {
            lattice_core::project::document_engine_change_holds(&root, document, change)
        });
        if document.is_none() {
            match self.queued_build.take() {
                Some(next) => self.run_build(next, window, cx),
                None => self.settle_builds(cx),
            }
        }
        if matches!(document, Some((_, None))) {
            request.force |= self.build_once.forced;
        }
        document.map(Some)
    }

    /// What starts when a build ends: a Build current document asked for
    /// meanwhile, then the builds queued behind it, which it never stands
    /// in for (a save's build of the main document still runs).
    pub(in crate::shell) fn next_build(&mut self) -> Option<BuildRequest> {
        if !self.build_once.is_empty() {
            return Some(BuildRequest {
                queued: true,
                ..BuildRequest::once()
            });
        }
        self.queued_build.take()
    }

    /// Build current document: save, then build the file in front once as
    /// its own root. Asked of a file that has none, say why.
    pub(in crate::shell) fn build_current_document(
        &mut self,
        _: &BuildCurrentDocument,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.current_document(cx) {
            Ok(document) => {
                self.show_project_pdf(window, cx);
                self.build_once.ask(&document, false);
                self.run_build(BuildRequest::once(), window, cx);
            }
            Err(reason) => notices::error(t!("Build current document"), tr(reason), cx),
        }
    }
}

/// What a build compiles: `document` once as its own root for Build current
/// document, else the root the project's rule picks with `document` open.
/// `once`: this file as its own root, and the engine change it rebuilds, if any.
pub(super) fn target(document: Option<&str>, once: Option<Option<u64>>) -> BuildTarget<'_> {
    match (document, once) {
        (Some(document), Some(Some(change))) => BuildTarget::Retry(document, change),
        (Some(document), Some(None)) => BuildTarget::Current(document),
        (open, _) => BuildTarget::Open(open),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The approved engine plan: a diagnostic's retry and its Undo rebuild the
    /// document they were asked of, whatever else is asked meanwhile. States
    /// what must hold of each build taken, over seeded orders that replay.
    #[test]
    fn a_retry_keeps_its_place_whatever_else_is_asked() {
        const DOCUMENTS: [&str; 3] = ["main.tex", "cvpr/main_arxiv_zh.tex", "supplement.tex"];
        let mut seed: u64 = 0x1a77_1ce5;
        let mut below = |bound: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % bound
        };
        for case in 0..100 {
            let mut waiting = OnceBuilds::default();
            // The rule, apart from the queue: retries are built in the order
            // their documents were first asked, each with its last change (an
            // undo is a newer one); one whose change is gone is passed over,
            // and Build current document's comes after them.
            let mut owed: Vec<(String, u64)> = Vec::new();
            // The changes that no longer stand.
            let mut gone = std::collections::BTreeSet::new();
            let mut current = None;
            for step in 0..60u64 {
                let document = DOCUMENTS[below(3) as usize];
                // The second half only builds, so nothing is left waiting.
                match if step < 30 { below(5) } else { 4 } {
                    0 => {
                        waiting.retry(document, step);
                        match owed.iter_mut().find(|(asked, _)| asked == document) {
                            Some(asked) => asked.1 = step,
                            None => owed.push((document.to_string(), step)),
                        }
                    }
                    1 => {
                        waiting.current = Some(document.to_string());
                        current = Some(document.to_string());
                    }
                    // Build and Clean rebuild drop only Build current document's.
                    2 => (waiting.current, current) = (None, None),
                    // A file is deleted, or its engine chosen again elsewhere.
                    3 => gone.extend(
                        (owed.iter())
                            .find(|(asked, _)| asked == document)
                            .map(|(_, change)| *change),
                    ),
                    _ => {
                        let at = format!("case {case} step {step}");
                        let taken = waiting.take(|_, change| !gone.contains(&change));
                        let expected = match owed.iter().position(|(_, c)| !gone.contains(c)) {
                            Some(first) => {
                                let (document, change) = owed.drain(..=first).next_back().unwrap();
                                Some((document, Some(change)))
                            }
                            None => {
                                owed.clear();
                                current.take().map(|document| (document, None))
                            }
                        };
                        assert_eq!(taken, expected, "{at}");
                    }
                }
            }
            assert!(waiting.is_empty(), "case {case}");
        }
    }

    #[test]
    fn only_a_tex_file_with_its_own_document_class_builds_on_its_own() {
        let root = "\\documentclass{article}\n\\begin{document}x\\end{document}\n";
        assert_eq!(blocker("supplement.tex", root), None);
        assert_eq!(blocker("cvpr/Rebuttal.TEX", root), None);
        assert_eq!(
            blocker("figures/plot.tex", "\\documentclass[tikz]{standalone}\n"),
            None
        );
        // A chapter, or a class that is only in a comment.
        assert_eq!(
            blocker("methods.tex", "\\section{Methods}\n"),
            Some(NO_DOCUMENT_CLASS)
        );
        assert_eq!(
            blocker(
                "draft.tex",
                "% \\documentclass{article}\n\\section{Draft}\n"
            ),
            Some(NO_DOCUMENT_CLASS)
        );
        // Typst is out of scope; other files have nothing to build.
        assert_eq!(blocker("notes.typ", "= Notes\n"), Some(TYPST_FILE));
        assert_eq!(blocker("refs.bib", root), Some(NO_LATEX_FILE));
        assert_eq!(blocker("README.md", root), Some(NO_LATEX_FILE));
    }
}
