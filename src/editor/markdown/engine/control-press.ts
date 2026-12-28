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
import { Plugin } from "@tiptap/pm/state";
import { beginItemDrag } from "./chrome/item-drag";
import { leaveRestingSource } from "./resting-source";

/** The bars of a code block, callout and accordion (their views), which are no text to put a caret in. */
const HEADERS = ".lx-md-code-header, .lx-md-callout-header, .lx-md-accordion-header";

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
