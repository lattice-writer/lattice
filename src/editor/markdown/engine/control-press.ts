/**
 * Pressing a control drawn inside the document leaves every HTML block drawn.
 * WebKit focuses the editor at the press, and a caret resting in an HTML
 * block (where a file that opens with one puts it) then turns that block into
 * its source: everything below moves and the release misses the control.
 */
import { Extension } from "@tiptap/core";
import type { Node as PmNode } from "@tiptap/pm/model";
import { NodeSelection, Plugin, TextSelection } from "@tiptap/pm/state";
import type { EditorView } from "@tiptap/pm/view";

/** Where the document's first text outside source and code begins, or null. */
function firstText(doc: PmNode): number | null {
  let start: number | null = null;
  doc.descendants((node, position) => {
    if (start === null && node.isTextblock && !node.type.spec.code) start = position + 1;
    return start === null;
  });
  return start;
}

/**
 * Before the text takes a focus the writer did not put in it: a caret resting
 * in an HTML block's source would open that block, so it moves to the first
 * ordinary text, or selects the block where there is none.
 */
export function leaveRestingSource(view: EditorView) {
  if (view.hasFocus()) return;
  const { doc, selection, tr } = view.state;
  if (!(selection instanceof TextSelection) || selection.$from.parent.type.name !== "latticeRawBlock") return;
  const text = firstText(doc);
  view.dispatch(tr.setSelection(text === null
    ? NodeSelection.create(doc, selection.$from.before())
    : TextSelection.create(doc, text)));
}

export const ControlPress = Extension.create({
  name: "latticeControlPress",
  addProseMirrorPlugins: () => [new Plugin({
    // A listener of its own: the node views keep these events from ProseMirror's handlers.
    view: (view) => {
      const press = (event: MouseEvent) => {
        const control = (event.target as Element).closest("button, input[type=checkbox]");
        if (!control) return;
        event.preventDefault();
        // Ticking a task focuses the editor itself (Tiptap's TaskItem), so the caret has to move first.
        if (control.localName === "input") leaveRestingSource(view);
      };
      view.dom.addEventListener("mousedown", press);
      return { destroy: () => view.dom.removeEventListener("mousedown", press) };
    },
  })],
});
