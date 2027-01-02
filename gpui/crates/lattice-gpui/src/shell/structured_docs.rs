//! What the window does with a structured document's news
//! (`use-document-surfaces.tsx`): an Open Slide deck's selection and pending
//! edits go to the Agent as its `presentation` context, and a deck with an
//! uncommitted edit is kept out of Overleaf uploads until it lands. A deck
//! is editable as its file is (`editorEditableForPath`): a read-only role
//! on a linked Overleaf project, or a running compile repair, shows it as it is.

use gpui::{Context, Entity};
use lattice_editor::write::{self, ReadOnly};

use super::Shell;
use crate::editor_panel::EditorPanel;

impl Shell {
    /// Each open editor, its source and any deck or visual Markdown editor,
    /// is editable as its file is (`editorEditableForPath`): not while a
    /// compile repair runs, nor where the Overleaf link keeps it read-only.
    pub(super) fn show_editable(&mut self, cx: &mut Context<Self>) {
        let repairing = self.build_panel.read(cx).repair_busy();
        if let Some(root) = self.root(cx) {
            let read_only = if repairing {
                ReadOnly::All
            } else {
                self.overleaf.read(cx).read_only(&root, cx)
            };
            write::set_read_only(root, read_only, cx);
        }
        for editor in self.open_editors() {
            let panel = editor.read(cx);
            // A file from outside the project is only ever read.
            let bridge = self.overleaf.read(cx);
            let editable = panel.origin().is_none()
                && !repairing
                && bridge.may_edit(panel.relative(), cx)
                && (!bridge.collaborates()
                    || bridge.can_review()
                    || bridge.doc_of_path(panel.relative()).is_none()
                    || !crate::history::conflicts::has_conflict_markers(&panel.overleaf_text(cx)));
            // A drafted file stays locked; the gate learns whether it may
            // still be written.
            let drafting = panel.drafting(cx);
            let gate = panel.lattice_editor().read(cx).draft().cloned();
            let zed = panel.editor().clone();
            let document = panel.structured().or(panel.markdown_document()).cloned();
            let buffer = panel.buffer_id();
            // A Markdown page locks itself during a draft and stays writable.
            let page_drafts = panel.markdown_document().is_some();
            write::set_held(buffer, !editable, cx);
            let changed = zed.update(cx, |zed, cx| {
                let changed = !drafting && zed.read_only(cx) == editable;
                if changed {
                    zed.set_read_only(!editable);
                    cx.notify();
                }
                changed
            });
            if let Some(gate) = gate {
                gate.update(cx, |gate, _| gate.set_held(!editable));
            }
            // Conflict choices show only where the file can be edited.
            if changed {
                editor.update(cx, |panel, cx| panel.paint_conflicts(cx));
            }
            if let Some(document) = document {
                document.update(cx, |document, cx| {
                    document.set_editable(editable && (!drafting || page_drafts), cx)
                });
            }
        }
        // What may be written just changed: a draft or a read-only role ended.
        self.retry_held_figures(cx);
    }

    /// `editor`'s deck or visual Markdown editor reported a new context.
    pub(super) fn surface_context_changed(
        &mut self,
        editor: &Entity<EditorPanel>,
        cx: &mut Context<Self>,
    ) {
        let (path, pending) = {
            let panel = editor.read(cx);
            let pending = panel
                .structured()
                .is_some_and(|document| document.read(cx).deck_pending_edits());
            (panel.relative().to_string(), pending)
        };
        self.overleaf
            .update(cx, |bridge, _| bridge.set_whole_file_draft(&path, pending));
        // The paper in front's reading text reports its selection too.
        let paper_text = self
            .agent_paper(cx)
            .is_some_and(|reader| reader.read(cx).editor() == Some(editor));
        if self.active_editor().as_ref() == Some(editor) || paper_text {
            self.push_agent_workspace(cx);
        }
    }
}
