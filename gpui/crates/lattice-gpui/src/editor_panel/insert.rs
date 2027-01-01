//! What inserting a figure or a table asks of an editor
//! (`crate::insert`, `shell/insert_flow.rs`): its text and caret, as byte
//! offsets, and one edit with the caret placed after it, undone with ⌘Z as
//! typing is, the keyboard back in the text.

use editor::{MultiBufferOffset, SelectionEffects, ToOffset as _, scroll::Autoscroll};
use gpui::{App, Context, Focusable as _, Window};
use lattice_editor::write::{self, Pass, Refusal};

use super::EditorPanel;

impl EditorPanel {
    /// Whether figures go into this file: LaTeX or Markdown.
    pub fn inserts_figures(&self) -> bool {
        let relative = self.relative().to_ascii_lowercase();
        relative.ends_with(".tex") || relative.ends_with(".md")
    }

    /// Check before opening a dialog or importing a file. A pass lasts only
    /// for one synchronous edit, so the write must ask again.
    pub(crate) fn takes_insert_or_say(&self, cx: &mut App) -> bool {
        self.insert_pass_or_say(cx).is_some()
    }

    fn insert_pass_or_say(&self, cx: &mut App) -> Option<Pass> {
        if let Some(pass) = self.pass(cx) {
            return Some(pass);
        }
        let file = self.path().to_path_buf();
        let refusal = if self.drafting(cx) {
            Refusal::Drafted(file)
        } else {
            Refusal::ReadOnly(file)
        };
        crate::leave::say(&refusal, cx);
        None
    }

    /// Whether ⌘V here pastes an image as a figure: a LaTeX or Markdown
    /// file, and an image on the clipboard with no text beside it (a copied
    /// passage that carries a picture pastes as text).
    pub fn pastes_image(&self, cx: &App) -> bool {
        if !self.inserts_figures() {
            return false;
        }
        let Some(item) = cx.read_from_clipboard() else {
            return false;
        };
        let entries = item.entries();
        entries
            .iter()
            .any(|entry| matches!(entry, gpui::ClipboardEntry::Image(_)))
            && !entries
                .iter()
                .any(|entry| matches!(entry, gpui::ClipboardEntry::String(_)))
    }

    /// What ⌘V writes here of a copy from a PDF: in a `.tex` file, its prose
    /// with `%`, `&`, `#` and `_` escaped.
    pub fn pastes_pdf_copy(&self, cx: &App) -> Option<String> {
        if !self.relative().to_ascii_lowercase().ends_with(".tex") {
            return None;
        }
        let item = cx.read_from_clipboard()?;
        // Only a string carries metadata, and only while its text is the one
        // it was written with.
        item.entries().iter().find_map(|entry| match entry {
            gpui::ClipboardEntry::String(string) => {
                let copy = string.metadata_json::<crate::pdf::PdfCopy>()?;
                crate::pdf::escaped(string.text(), &copy.pdf_escapes)
            }
            _ => None,
        })
    }

    /// The editable figure ⌘V pastes here: a LaTeX file, and a manifest in the
    /// clipboard's HTML (`insert/editable_figure_paste.rs`).
    pub fn pastes_editable_figure(&self) -> Option<lattice_core::project::FigureManifest> {
        if !self.relative().to_ascii_lowercase().ends_with(".tex") {
            return None;
        }
        crate::insert::editable_figure_paste::manifest_from_html(&crate::native::clipboard_html()?)
    }

    /// The buffer as it is now, for scripted checks of what reads it.
    pub fn buffer_snapshot(&self, cx: &App) -> language::BufferSnapshot {
        self.buffer.read(cx).snapshot()
    }

    /// The buffer's text and the caret's offset in it.
    pub fn text_and_caret(&self, cx: &App) -> (String, usize) {
        let editor = self.editor().read(cx);
        let buffer = editor.buffer().read(cx).snapshot(cx);
        let caret = editor.selections.newest_anchor().head().to_offset(&buffer);
        (buffer.text(), caret.0)
    }

    /// Write `insert` over `from..to` and put the caret at `caret` in the
    /// new text, scrolled into view. On refusal, say why and return false
    /// so the caller can keep the writer's input.
    pub fn replace_range(
        &mut self,
        from: usize,
        to: usize,
        insert: &str,
        caret: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(pass) = self.insert_pass_or_say(cx) else {
            return false;
        };
        let editor = self.editor().clone();
        editor.update(cx, |editor, cx| {
            editor.buffer().update(cx, |buffer, cx| {
                write::buffer::multibuffer_edit(
                    &pass,
                    buffer,
                    [(MultiBufferOffset(from)..MultiBufferOffset(to), insert)],
                    cx,
                );
            });
            let at = MultiBufferOffset(caret);
            editor.change_selections(
                SelectionEffects::scroll(Autoscroll::center()),
                window,
                cx,
                |selections| selections.select_ranges([at..at]),
            );
        });
        window.focus(&editor.focus_handle(cx), cx);
        true
    }
}
