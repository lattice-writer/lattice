/**
 * Pressing a control drawn inside the document leaves every HTML block drawn.
 * WebKit focuses the editor at the press, and a caret resting in an HTML
 * block (where a file that opens with one puts it) then turns that block into
 * its source: everything below moves and the release misses the control. A
 * block's header counts as a control, its blank room included.
 *
 * A task's box also drags its item: a checklist's row has no bullet to drag,
 * and its first row's grip is the list's.
 */
import { Extension } from "@tiptap/core";
import type { Node as PmNode } from "@tiptap/pm/model";
import { NodeSelection, Plugin, TextSelection } from "@tiptap/pm/state";
import type { EditorView } from "@tiptap/pm/view";
import { beginItemDrag } from "./chrome/item-drag";

/** The bars of a code block, callout and accordion (their views), which are no text to put a caret in. */
const HEADERS = ".lx-md-code-header, .lx-md-callout-header, .lx-md-accordion-header";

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
        const target = event.target as Element;
        const control = target.closest("button, input[type=checkbox]");
        if (!control) return;
        event.preventDefault();
        // Ticking a task focuses the editor itself (Tiptap's TaskItem), so the caret has to move first.
        if (control.localName === "input") leaveRestingSource(view);
      };
      // Before ProseMirror's own handler, which would otherwise take the press and focus the text on the release.
      const pressHeader = (event: MouseEvent) => {
        const target = event.target as Element;
        if (target.closest(HEADERS) && !target.closest("button, input, textarea, select")) event.preventDefault();
      };
      const dragTask = (event: PointerEvent) => {
        const box = (event.target as Element).closest("li[data-type=taskItem] > label");
        const item = box?.parentElement;
        if (!item || event.button !== 0 || !view.editable) return;
        const position = view.posAtDOM(item, 0) - 1;
        beginItemDrag(view, { element: item, position, kind: "item" }, event, () => {});
      };
      view.dom.addEventListener("mousedown", press);
      view.dom.addEventListener("mousedown", pressHeader, true);
      view.dom.addEventListener("pointerdown", dragTask);
      return {
        destroy: () => {
          view.dom.removeEventListener("mousedown", press);
          view.dom.removeEventListener("mousedown", pressHeader, true);
          view.dom.removeEventListener("pointerdown", dragTask);
        },
      };
    },
  })],
});
