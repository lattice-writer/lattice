/**
 * Keeping an HTML block drawn when the editor takes a focus: apart from
 * control-press.ts so that the drag it starts can use this too.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import type { Node as PmNode } from "@tiptap/pm/model";
import { NodeSelection, TextSelection } from "@tiptap/pm/state";
import type { EditorView } from "@tiptap/pm/view";
import { inItemLead } from "./item-lead";

/** Where the document's first text outside source, code and hidden item leads begins, or null. */
function firstText(doc: PmNode): number | null {
  let start: number | null = null;
  doc.descendants((node, position) => {
    if (start === null && node.isTextblock && !node.type.spec.code && !inItemLead(doc.resolve(position + 1))) start = position + 1;
    return start === null;
  });
  return start;
}

/**
 * Before the text takes a focus the writer did not put in it: a caret resting
 * in an HTML block's source would open that block, and one in a hidden item
 * lead (item-lead.ts) would open its blank line, so it moves to the first
 * ordinary text, or selects the block where there is none.
 */
export function leaveRestingSource(view: EditorView) {
  if (view.hasFocus()) return;
  const { doc, selection, tr } = view.state;
  if (!(selection instanceof TextSelection)) return;
  const lead = inItemLead(selection.$from);
  if (!lead && selection.$from.parent.type.name !== "latticeRawBlock") return;
  const text = firstText(doc);
  view.dispatch(tr.setSelection(text === null
    ? NodeSelection.create(doc, lead ? selection.$from.after() : selection.$from.before())
    : TextSelection.create(doc, text)));
}
