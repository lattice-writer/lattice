/** Marks the editor's frame when its lines are long (../../wide-measure.ts), and when it is narrow. */
import { Extension } from "@tiptap/core";
import { Plugin } from "@tiptap/pm/state";
import { SPLIT_PREVIEW_MIN_WIDTH, SPLIT_SOURCE_MIN_WIDTH } from "../../../app/window-layout";
import { watchWideMeasure } from "../../wide-measure";

/** Keep `frame` marked `data-narrow` while a split could not fit side by side in it; returns how to stop. */
function watchNarrowFrame(frame: Element): () => void {
  if (typeof ResizeObserver === "undefined") return () => {};
  let next: number | null = null;
  const observer = new ResizeObserver(() => {
    if (next !== null) cancelAnimationFrame(next);
    // A frame later, as in wide-measure.ts: the new margin changes the frame's height.
    next = requestAnimationFrame(() => {
      next = null;
      const width = frame.clientWidth;
      // A hidden pane measures nothing; it keeps its mark until it is shown.
      if (width > 0) frame.toggleAttribute("data-narrow", width < SPLIT_SOURCE_MIN_WIDTH + SPLIT_PREVIEW_MIN_WIDTH + 1);
    });
  });
  observer.observe(frame);
  return () => {
    observer.disconnect();
    if (next !== null) cancelAnimationFrame(next);
  };
}

export const WideLineHeight = Extension.create({
  name: "latticeWideLineHeight",
  addProseMirrorPlugins: () => [new Plugin({
    view: (view) => {
      // The surface joins its frame after the view is made (EditorContent moves it there).
      let stop: (() => void) | null = null;
      const attach = () => {
        const frame = stop ? null : view.dom.closest(".lx-md-editor");
        if (!frame) return;
        const stops = [watchWideMeasure(view.dom, frame), watchNarrowFrame(frame)];
        stop = () => stops.forEach((each) => each());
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
