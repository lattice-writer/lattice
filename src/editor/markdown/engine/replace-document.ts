/**
 * Showing canonical Markdown, the text the host holds, in the visual editor.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import type { Node as PmNode } from "@tiptap/pm/model";
import { NodeSelection, Selection } from "@tiptap/pm/state";
import type { Editor } from "@tiptap/react";
import { CANONICAL } from "./canonical-meta";

/**
 * Replace the editor's document without an undo step, an update event, or a
 * publication. Only the blocks that differ are replaced, so formulas and
 * images elsewhere stay mounted when canonical text comes back.
 *
 * A selected block stays selected in its new text (undoing a resize, or a
 * write from elsewhere): mapped, the selection would fall on the nearest text,
 * which for an HTML block is its source, and open it.
 */
export function replaceDocument(editor: Editor, doc: PmNode, caretAtStart = false) {
  const current = editor.state.doc;
  let start = 0;
  let from = 0;
  while (start < current.childCount && start < doc.childCount && current.child(start).eq(doc.child(start))) {
    from += current.child(start).nodeSize;
    start += 1;
  }
  let end = 0;
  let to = current.content.size;
  let newTo = doc.content.size;
  while (
    end < current.childCount - start && end < doc.childCount - start
    && current.child(current.childCount - 1 - end).eq(doc.child(doc.childCount - 1 - end))
  ) {
    to -= current.child(current.childCount - 1 - end).nodeSize;
    newTo -= doc.child(doc.childCount - 1 - end).nodeSize;
    end += 1;
  }
  if (start === current.childCount && start === doc.childCount) return;
  const transaction = editor.state.tr.replaceWith(from, to, doc.slice(from, newTo).content);
  const { selection } = editor.state;
  // Its position holds only while nothing before it changed; a block that merely moved is mapped to its new place.
  const unchangedTo = current.content.findDiffStart(doc.content) ?? 0;
  if (selection instanceof NodeSelection && selection.from <= unchangedTo && doc.nodeAt(selection.from)?.type === selection.node.type) {
    transaction.setSelection(NodeSelection.create(transaction.doc, selection.from));
  }
  // A first document opens with the caret at its start, as one read at creation does.
  if (caretAtStart) transaction.setSelection(Selection.atStart(transaction.doc));
  transaction.setMeta(CANONICAL, true).setMeta("addToHistory", false).setMeta("preventUpdate", true);
  editor.view.dispatch(transaction);
}
