//! Build current document (lattice#1425): the .tex in front, compiled once
//! as its own root while the project's main document stays as the writer set
//! it, for a supplement or a rebuttal beside a paper. lattice-core records it
//! as a one-off root (BuildTarget::Current), as it does a standalone figure:
//! its PDF takes the live tab, the main document's moves to a tab of its own,
//! and the next Build, or a save's build, compiles the main document again.

use gpui::{App, Context, Window};
use language::Bias;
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

    /// What starts when a build ends: a Build current document asked for
    /// meanwhile, then the builds queued behind it, which it never stands
    /// in for (a save's build of the main document still runs).
    pub(in crate::shell) fn next_build(&mut self) -> Option<BuildRequest> {
        if self.build_once.is_some() {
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
                self.build_once = Some(document);
                self.run_build(BuildRequest::once(), window, cx);
            }
            Err(reason) => notices::error(t!("Build current document"), tr(reason), cx),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
