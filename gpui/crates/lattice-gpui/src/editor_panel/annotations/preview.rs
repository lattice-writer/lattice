//! Annotations made in a Markdown file's visual editor (Split and Preview).
//! The app cannot draw over the page, so the page draws the note form
//! itself, the source's own (`annotation-form.tsx`), on the selection:
//! its toolbar's Annotate opens it, and so does the window's Annotate
//! selection while the selection is the page's. Its Save comes here
//! (`MarkdownEvent::Annotate`) and is added as the source's Save adds a
//! note, on the buffer's text, only while the passage it quoted is still
//! where the page said; the page hears whether it was saved, or why not.
//! A `.tex` file's Visual page takes the window's Annotate selection the
//! same way, opening the form its own toolbar's Annotate opens.

use gpui::{Context, Entity, Window};
use lattice_i18n::t;

use super::super::{DocumentView, EditorPanel, EditorPanelEvent};
use crate::annotations::{
    AnnotationRequest,
    model::{self, Intent},
    store,
};
use crate::structured::{StructuredDocument, VisualNote};

impl EditorPanel {
    /// Annotate selection, when the selection is a visual editor's: a `.tex`
    /// file's while its Visual page is in front, which alone knows whether it
    /// has one and so is always asked. A Markdown file's: always in Preview,
    /// which shows nothing else (the hidden source's selection is not the
    /// writer's), and in Split while the source has none, as the Agent reads
    /// the selection. `None` when the source's selection is the one to
    /// annotate; otherwise whether the page has a selection to open its note
    /// form on.
    pub(super) fn annotate_in_preview(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<bool> {
        if self.shows_latex_visual(cx) {
            let document = self.latex_visual_document().cloned()?;
            // The note form's field takes the keys: the page must hold them.
            self.focus_visual_page(window, cx);
            document.update(cx, |document, cx| document.annotate_selection(cx));
            return Some(true);
        }
        let document = self.markdown_document().cloned()?;
        match self.document_view() {
            Some(DocumentView::Preview) => {}
            Some(DocumentView::Split) if self.selected_range(cx).is_none() => {}
            _ => return None,
        }
        if document.read(cx).visual_selection().is_none() {
            return Some(false);
        }
        // The note form's field takes the keys: the page must hold them.
        if let Some(island) = document.read(cx).island().cloned() {
            island.update(cx, |island, cx| island.focus_page(window, cx));
        }
        document.update(cx, |document, cx| document.annotate_selection(cx));
        Some(true)
    }

    /// Copy Without LaTeX outside a PDF: the Markdown page copies its own
    /// selection, if it is the one being worked in.
    pub(crate) fn copy_without_latex(&mut self, cx: &mut Context<Self>) {
        let shown = matches!(
            self.document_view(),
            Some(DocumentView::Preview | DocumentView::Split)
        );
        if let Some(document) = self.markdown_document().cloned().filter(|_| shown) {
            document.update(cx, |document, cx| document.copy_symbols(cx));
        }
    }

    /// The page's note form saved `note`: add it on the file, or refuse it
    /// when its range no longer holds the passage the form quoted (an edit
    /// landed meanwhile), and answer the page.
    pub(in crate::editor_panel) fn save_preview_note(
        &mut self,
        document: &Entity<StructuredDocument>,
        note: &VisualNote,
        cx: &mut Context<Self>,
    ) {
        let text = self.buffer.read(cx).text();
        let units = model::Utf16::new(&text);
        let range = units.to_byte(note.from).zip(units.to_byte(note.to));
        let root = self.project_root(cx);
        let author = store::author(&root, cx);
        let made = range
            .filter(|(start, end)| text.get(*start..*end) == Some(note.quote.as_str()))
            .and_then(|(start, end)| {
                let intent = note.intent.as_deref().and_then(Intent::parse);
                model::new_note(
                    &self.relative,
                    &text,
                    start,
                    end,
                    &note.body,
                    intent,
                    &author,
                )
            });
        let answer = match made {
            None => {
                Err(t!("The selected text changed. Select it again before commenting.").to_string())
            }
            Some(made) => {
                let added = store::store(cx).update(cx, |store, cx| store.add(&root, made, cx));
                if let Some(id) = &added {
                    self.place_annotations(cx);
                    cx.emit(EditorPanelEvent::Annotation(AnnotationRequest::Created(
                        id.clone(),
                    )));
                    if note.revise {
                        cx.emit(EditorPanelEvent::Annotation(AnnotationRequest::Revise(
                            id.clone(),
                        )));
                    }
                }
                Ok(added.is_some())
            }
        };
        document.update(cx, |document, cx| {
            document.annotated(note.request, answer, cx)
        });
    }
}
