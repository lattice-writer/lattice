//! A drawing dropped from Finder onto a LaTeX editor, as the Tauri app takes
//! it (`dropDrawingFile`, `dropDrawingAt`): one `.svg`, `.drawio` or `.dio`
//! is copied into `figures/` (or used where it lies in the project) and made
//! an editable figure by lattice-core (`import_drawing_path`: Inkscape or
//! draw.io renders it beside its source, with an entry file whose first line
//! names the drawing, so Edit figure source finds it), then its `\input` goes
//! in under the pointer, as a whole float on an empty body line, with what a
//! root document's preamble lacks (`insert/editable_figure.rs`). The drop's
//! window point becomes an offset only once the import is done, as
//! `dropDrawingAt` takes `posAtCoords` then, so text typed meanwhile moves
//! it; off the editor's text by then, the figure goes in over the selection.
//!
//! The figure goes into the editor it was dropped on (the Tauri app uses the
//! LaTeX editor last focused, the one under the pointer when it is there).
//! Several drawings, or one dropped on a Markdown editor, take the usual
//! figure path.

use crate::leave::permit_new_or_say;
use lattice_editor::write::disk;
use std::path::{Path, PathBuf};

use gpui::{AppContext as _, Context, Pixels, Point, WeakEntity, Window};
use lattice_core::project as core_project;
use lattice_i18n::t;

use super::Shell;
use crate::{
    confirm::{self, Confirm},
    editor_panel::EditorPanel,
    insert::{
        editable_figure::figure_changes,
        figure_preamble::{needs_confirmation, preamble_files, preamble_lines_to_add},
    },
    notices,
};

/// Whether `path` is a drawing lattice-core can render (`isConvertibleDrawing`).
pub(super) fn is_drawing(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            matches!(
                extension.to_ascii_lowercase().as_str(),
                "svg" | "drawio" | "dio"
            )
        })
}

/// Whether a drop of `paths` on `editor` is one drawing made an editable
/// figure there: exactly one drawing, on a LaTeX source.
pub(super) fn takes_drawing(paths: &[PathBuf], editor: &EditorPanel) -> bool {
    matches!(paths, [path] if is_drawing(path))
        && editor.relative().to_ascii_lowercase().ends_with(".tex")
}

impl Shell {
    /// Make the dropped `drawing` an editable figure, and put it into
    /// `editor` under `point` (where it was dropped, in window coordinates),
    /// else over its selection.
    pub(super) fn drop_drawing(
        &mut self,
        drawing: PathBuf,
        editor: WeakEntity<EditorPanel>,
        point: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(project) = self.project.clone() else {
            return;
        };
        if !editor
            .upgrade()
            .is_some_and(|editor| editor.update(cx, |editor, cx| editor.takes_insert_or_say(cx)))
        {
            return;
        }
        let root = project.read(cx).root().to_path_buf();
        let dropped = drawing.to_string_lossy().into_owned();
        let Some(permit) = permit_new_or_say(&root, |_| false, cx) else {
            return;
        };
        let made =
            cx.background_spawn(async move { disk::import_drawing_path(&permit, &root, &dropped) });
        cx.spawn_in(window, async move |this, cx| {
            let made = made.await;
            this.update_in(cx, |this, window, cx| {
                if let Some(project) = &this.project {
                    project.update(cx, |project, cx| project.entries_changed(cx));
                }
                let figure = match made {
                    Ok(figure) => figure,
                    Err(error) => {
                        notices::error(t!("Could not update the figure"), error, cx);
                        return;
                    }
                };
                // The editor may have closed meanwhile: the files stay.
                let Some(editor) = editor.upgrade() else {
                    return;
                };
                let at = editor.update(cx, |editor, cx| editor.offset_under(point, window, cx));
                this.put_figure(&editor, at, &figure, &[], "", window, cx);
            })
            .ok();
        })
        .detach();
    }
}

impl Shell {
    /// Put the imported `figure` into `editor` at `at` (else over its
    /// selection), with what a root document's preamble lacks of its packages
    /// and `preamble` lines (`known` is the text of the files that preamble
    /// loads), and give the editor the focus.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn put_figure(
        &mut self,
        editor: &gpui::Entity<EditorPanel>,
        at: Option<usize>,
        figure: &core_project::ImportedFigure,
        preamble: &[String],
        known: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (text, caret) = editor.read(cx).text_and_caret(cx);
        let range = match at {
            // From `offset_under` on this text, so on a character boundary.
            Some(at) => at..at,
            None => editor.read(cx).selected_range(cx).unwrap_or(caret..caret),
        };
        let changes = figure_changes(
            &text,
            range.start,
            range.end,
            &figure.directory,
            &figure.entry,
            &figure.packages,
            preamble,
            known,
        );
        let (edits, caret) = changes.ordered();
        editor.update(cx, |editor, cx| {
            for (ix, edit) in edits.iter().enumerate() {
                let end = if ix + 1 == edits.len() {
                    caret
                } else {
                    edit.from + edit.insert.len()
                };
                editor.replace_range(edit.from, edit.to, &edit.insert, end, window, cx);
            }
        });
        self.set_active_editor(Some(editor.downgrade()), cx);
        window.focus(&gpui::Focusable::focus_handle(editor.read(cx), cx), cx);
        if !changes.unplaced.is_empty() {
            let lines = changes.unplaced.join(" ");
            notices::info(
                t!("Figures"),
                t!(
                    "Add to the main document's preamble: {lines}",
                    lines = lines
                ),
                cx,
            );
        }
    }

    /// A figure pasted with its drawing's source file (`pasteEditableFigure`):
    /// lattice-core writes its files into `figures/`, then its `\input` replaces
    /// the selection of `editor`, with what a root document's preamble lacks.
    /// Preamble lines that do more than define are asked about before any of
    /// that, so Cancel leaves the project and the document as they were.
    pub(super) fn paste_editable_figure(
        &mut self,
        manifest: core_project::FigureManifest,
        editor: WeakEntity<EditorPanel>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !editor
            .upgrade()
            .is_some_and(|editor| editor.update(cx, |editor, cx| editor.takes_insert_or_say(cx)))
        {
            return;
        }
        if manifest.preamble.is_empty() {
            self.import_pasted_figure(manifest, editor, window, cx);
            return;
        }
        let (Some(project), Some(open)) = (self.project.clone(), editor.upgrade()) else {
            return;
        };
        let asked_in = project.entity_id();
        let root = project.read(cx).root().to_path_buf();
        let (source, _) = open.read(cx).text_and_caret(cx);
        let known = cx.background_spawn(async move { preamble_known(&root, &source) });
        cx.spawn_in(window, async move |this, cx| {
            let known = known.await;
            this.update_in(cx, |this, window, cx| {
                let Some(open) = editor.upgrade() else {
                    return;
                };
                if !this.shows_project(asked_in) {
                    return;
                }
                let (source, _) = open.read(cx).text_and_caret(cx);
                let lines =
                    preamble_lines_to_add(&source, &known, &manifest.preamble, &manifest.packages);
                if !needs_confirmation(&lines) {
                    this.import_pasted_figure(manifest, editor, window, cx);
                    return;
                }
                let message = t!(
                    "This figure wants to add these lines to the preamble. Add them?\n\n{lines}",
                    lines = lines.join("\n")
                )
                .to_string();
                // Titled by the question, as the Tauri app's dialog splits it.
                let end = message
                    .char_indices()
                    .find(|(_, c)| matches!(c, '?' | '？'))
                    .map_or(message.len(), |(at, c)| at + c.len_utf8());
                let (title, body) = message.split_at(end);
                let shell = cx.weak_entity();
                let question = Confirm::new(title.to_string())
                    .body(body.trim().to_string())
                    .confirm_label(t!("Add to preamble"))
                    .on_confirm(move |window, cx| {
                        shell
                            .update(cx, |shell, cx| {
                                // The files must not land in a project
                                // opened while the question was up.
                                if shell.shows_project(asked_in) {
                                    shell.import_pasted_figure(
                                        manifest.clone(),
                                        editor.clone(),
                                        window,
                                        cx,
                                    )
                                }
                            })
                            .ok();
                    });
                confirm::ask(question, cx);
            })
            .ok();
        })
        .detach();
    }

    fn shows_project(&self, id: gpui::EntityId) -> bool {
        self.project
            .as_ref()
            .is_some_and(|project| project.entity_id() == id)
    }

    /// Write the pasted figure's files and put it into `editor`.
    fn import_pasted_figure(
        &mut self,
        manifest: core_project::FigureManifest,
        editor: WeakEntity<EditorPanel>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(project) = self.project.clone() else {
            return;
        };
        // Asked again: a draft can have started while the question was up.
        if editor
            .upgrade()
            .is_some_and(|editor| !editor.update(cx, |editor, cx| editor.takes_insert_or_say(cx)))
        {
            return;
        }
        let root = project.read(cx).root().to_path_buf();
        // Read again after the import: the preamble's files say what is
        // already defined.
        let source = editor
            .upgrade()
            .filter(|_| !manifest.preamble.is_empty())
            .map(|editor| editor.read(cx).text_and_caret(cx).0);
        let Some(permit) = permit_new_or_say(&root, |_| false, cx) else {
            return;
        };
        let made = cx.background_spawn(async move {
            let made = disk::import_editable_figure(&permit, &root, &manifest, "figures");
            let known = source.map_or_else(String::new, |source| preamble_known(&root, &source));
            (made, manifest.preamble, known)
        });
        cx.spawn_in(window, async move |this, cx| {
            let (made, preamble, known) = made.await;
            this.update_in(cx, |this, window, cx| {
                if let Some(project) = &this.project {
                    project.update(cx, |project, cx| project.entries_changed(cx));
                }
                let figure = match made {
                    Ok(figure) => figure,
                    Err(error) => {
                        notices::error(t!("Figures"), error, cx);
                        return;
                    }
                };
                // The editor may have closed meanwhile: the files stay.
                let Some(editor) = editor.upgrade() else {
                    return;
                };
                this.put_figure(&editor, None, &figure, &preamble, &known, window, cx);
            })
            .ok();
        })
        .detach();
    }
}

/// The text of the files `source`'s preamble loads; one that cannot be read
/// defines nothing.
fn preamble_known(root: &Path, source: &str) -> String {
    preamble_files(source)
        .iter()
        .map(|path| core_project::read_file(root, path).unwrap_or_default())
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drawings_are_svg_drawio_and_dio() {
        for name in ["a.svg", "b.DRAWIO", "c.dio"] {
            assert!(is_drawing(Path::new(name)), "{name}");
        }
        for name in ["a.png", "b.pdf", "c"] {
            assert!(!is_drawing(Path::new(name)), "{name}");
        }
    }
}
