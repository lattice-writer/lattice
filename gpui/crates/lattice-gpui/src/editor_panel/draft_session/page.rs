//! Drafting in a `.tex` file's Visual page: the page keeps to the writing
//! point (`src/editor/latex/draft-gate.ts`), and the panel takes from it only
//! text put in there, through the same gate as the source's typing.

use editor::MultiBufferOffset;
use gpui::{Context, Entity, Focusable as _, Window};
use language::OffsetUtf16;
use lattice_editor::draft::page_insertion;
use serde_json::{Value, json};

use super::{EditorPanel, keys::Refused};
use crate::structured::{PageWrite, StructuredDocument};

impl EditorPanel {
    /// The keyboard back where the writer writes.
    pub(super) fn focus_writing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.focus_visual_page(window, cx) {
            window.focus(&self.editor.focus_handle(cx), cx);
        }
    }

    /// Tell the Visual page where a running draft writes. Deferred: views
    /// switch from paths that may be inside an update of `Lattice`, which
    /// holds the gate and cannot be read until that update ends.
    pub(in crate::editor_panel) fn forward_latex_draft(&mut self, cx: &mut Context<Self>) {
        let panel = cx.weak_entity();
        cx.defer(move |cx| {
            panel
                .update(cx, |panel, cx| panel.send_latex_draft(cx))
                .ok();
        });
    }

    fn send_latex_draft(&mut self, cx: &mut Context<Self>) {
        let Some(document) = self.latex_visual_document().cloned() else {
            return;
        };
        let draft = match self.draft_gate(cx) {
            Some(gate) => {
                let text = self.buffer.read(cx).snapshot();
                let rope = text.as_rope();
                let point = rope.offset_to_offset_utf16(gate.read(cx).point(cx));
                let length = rope.offset_to_offset_utf16(text.len());
                json!({ "point": point.0, "length": length.0 })
            }
            None => Value::Null,
        };
        document.update(cx, |document, cx| document.set_draft(draft, cx));
    }

    pub(super) fn clear_the_page_caret_line(&mut self, cx: &mut Context<Self>) {
        if let Some(document) = self
            .latex_visual_document()
            .filter(|_| self.shows_latex_visual(cx))
            .cloned()
        {
            document.update(cx, |document, cx| document.clear_draft_card(cx));
        }
    }

    pub(in crate::editor_panel) fn page_draft_refused(
        &mut self,
        kind: &str,
        cx: &mut Context<Self>,
    ) {
        let refused = match kind {
            "cut" => Refused::Cut,
            "undo" => Refused::Undo,
            _ => Refused::Delete,
        };
        self.say_refused(refused, cx);
    }

    pub(in crate::editor_panel) fn draft_page_composing(&self) -> bool {
        self.draft_session.page_composing
    }

    pub(in crate::editor_panel) fn set_page_draft_composing(&mut self, composing: bool) {
        self.draft_session.page_composing = composing;
    }

    /// A page's edit while drafting: only text put in at the writing point is
    /// taken, and the page gets the buffer's text back for anything else.
    pub(in crate::editor_panel) fn take_draft_page_edit(
        &mut self,
        document: &Entity<StructuredDocument>,
        base: &str,
        source: &str,
        claim: Option<&PageWrite>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = self.buffer.read(cx).text();
        let taken = claim.zip(self.draft_gate(cx)).and_then(|(claim, gate)| {
            let text = self.buffer.read(cx).snapshot();
            let point = text.offset_utf16_to_offset(OffsetUtf16(claim.at));
            // A base the buffer has moved past (a co-author typed meanwhile)
            // still says what was written, which goes in at the point as it is
            // now; a current one must also name that point.
            if base == current && point != gate.read(cx).point(cx) {
                return None;
            }
            let written = page_insertion(base, source, claim.at, &claim.replaced)?;
            Some((gate, written.to_owned(), claim.replaced.clone()))
        });
        let kept = taken.is_some_and(|(gate, written, replaced)| {
            gate.update(cx, |gate, cx| {
                gate.write_from_page(
                    &written,
                    &replaced,
                    window,
                    cx,
                    |editor, range, window, cx| {
                        let range = MultiBufferOffset(range.start)..MultiBufferOffset(range.end);
                        editor.transact(window, cx, |editor, _, cx| {
                            editor.edit([(range, written.as_str())], cx)
                        });
                    },
                )
            })
        });
        if !kept {
            let current = self.buffer.read(cx).text();
            document.update(cx, |document, cx| document.resend_source(current, cx));
        }
    }
}
