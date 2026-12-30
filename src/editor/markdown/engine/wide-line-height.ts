/** Marks the editor's frame when its lines are long (../../wide-measure.ts). */
import { Extension } from "@tiptap/core";
import { Plugin } from "@tiptap/pm/state";
import { watchWideMeasure } from "../../wide-measure";

export const WideLineHeight = Extension.create({
  name: "latticeWideLineHeight",
  addProseMirrorPlugins: () => [new Plugin({
    view: (view) => {
      // The surface joins its frame after the view is made (EditorContent moves it there).
      let stop: (() => void) | null = null;
      const attach = () => {
        const frame = stop ? null : view.dom.closest(".lx-md-editor");
        if (frame) stop = watchWideMeasure(view.dom, frame);
      };
      const first = requestAnimationFrame(attach);
      return {
        update: attach,
        destroy: () => {
          cancelAnimationFrame(first);
          stop?.();
        },
      };
    },
  })],
});
