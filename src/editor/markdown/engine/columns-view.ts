/**
 * A row of columns as drawn: the columns in one line, and between each two a
 * thin line as tall as the row whose drag changes how those two share it. The
 * widths are set on the frame as variables, so a drag redraws nothing of the
 * columns' own.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { t } from "@lingui/core/macro";
import type { Editor, NodeViewRenderer } from "@tiptap/core";
import type { Node as PmNode } from "@tiptap/pm/model";
import { dispatchBlocks } from "./block-copy";
import { dragBar, fitWidths, levelWidth, snapWidth } from "./media-row";
import { followResize, takeFocus } from "./views/edge-resize";
import "./columns.css";

const widthsOf = (node: PmNode): number[] => {
  const widths: number[] = [];
  node.forEach((column) => widths.push(Number(column.attrs.width)));
  return widths;
};

/** Write `widths` to the columns of the row at `pos`, as one undo step. */
function commit(editor: Editor, pos: number, node: PmNode, widths: readonly number[]): boolean {
  return dispatchBlocks(editor, (state) => {
    if (state.doc.nodeAt(pos) !== node) return null;
    const transaction = state.tr;
    let at = pos + 1;
    node.forEach((column, _offset, index) => {
      if (column.attrs.width !== widths[index]) transaction.setNodeAttribute(at, "width", widths[index]);
      at += column.nodeSize;
    });
    return transaction.docChanged ? transaction : null;
  });
}

export const columnsView: NodeViewRenderer = ({ node: first, editor, getPos }) => {
  let node = first;
  const dom = document.createElement("div");
  dom.className = "lx-md-columns-frame";
  const line = document.createElement("div");
  line.className = "lx-md-columns";
  dom.append(line);
  const bars: HTMLElement[] = [];

  const show = (widths: readonly number[]) => {
    const total = widths.reduce((sum, width) => sum + width, 0);
    dom.style.setProperty("--lx-col-count", String(widths.length));
    widths.forEach((width, index) => dom.style.setProperty(`--lx-col-${index + 1}`, String(width)));
    let before = 0;
    bars.forEach((bar, index) => {
      before += widths[index]!;
      bar.style.setProperty("--lx-col-before", String(before / total));
      bar.style.setProperty("--lx-col-index", String(index + 1));
      bar.setAttribute("aria-valuenow", String(widths[index]));
    });
  };

  const set = (widths: readonly number[]): boolean => {
    const pos = getPos();
    return typeof pos === "number" && commit(editor, pos, node, widths);
  };
  // A pointer's resize hands the focus to the text, for ⌘Z; the arrow keys keep it on the line they move.
  const setByPointer = (widths: readonly number[]) => {
    if (set(widths)) takeFocus(editor);
  };

  // The same two labels a row of pictures shows while its line is dragged (media-row-view.tsx).
  const label = (className: string, text: string): HTMLElement => {
    const element = document.createElement("span");
    element.className = className;
    element.textContent = text;
    return element;
  };
  const measure = (bar: number, widths: readonly number[], level: boolean) => {
    bars[bar]!.replaceChildren(
      // eslint-disable-next-line lingui/no-unlocalized-strings -- class names and a figure
      label("lx-md-row-share is-before", `${widths[bar]}%`),
      // eslint-disable-next-line lingui/no-unlocalized-strings -- class names and a figure
      label("lx-md-row-share is-after", `${widths[bar + 1]}%`),
      ...(level ? [label("lx-md-row-level", t`Same width`)] : []),
    );
  };

  const grab = (bar: number, event: PointerEvent) => {
    if (event.button !== 0 || !editor.isEditable) return;
    const gap = parseFloat(getComputedStyle(line).columnGap) || 0;
    const room = line.getBoundingClientRect().width - gap * (node.childCount - 1);
    if (room <= 0) return;
    // A press alone writes nothing; the first move fits a row that does not fill the line.
    const start = fitWidths(widthsOf(node));
    const share = start.reduce((sum, width) => sum + width, 0);
    const level = levelWidth(start, bar, []).left;
    const startX = event.clientX;
    let latest: number[] | null = null;
    dom.setAttribute("data-sizing", "");
    bars[bar]!.setAttribute("data-active", "");
    followResize(event as unknown as Parameters<typeof followResize>[0], "width", (move) => {
      const snap = snapWidth(start[bar]! + ((move.clientX - startX) / room) * share, level);
      latest = dragBar(start, bar, snap.wanted);
      show(latest);
      measure(bar, latest, snap.snapped);
    }, (released) => {
      dom.removeAttribute("data-sizing");
      bars[bar]!.removeAttribute("data-active");
      bars[bar]!.replaceChildren();
      show(widthsOf(node));
      if (released && latest) setByPointer(latest);
    });
  };

  const barAt = (index: number): HTMLElement => {
    const bar = document.createElement("div");
    bar.className = "lx-md-columns-bar";
    bar.contentEditable = "false";
    bar.tabIndex = 0;
    bar.setAttribute("role", "separator");
    bar.setAttribute("aria-orientation", "vertical");
    bar.setAttribute("aria-label", t`Resize the two beside this line`);
    bar.addEventListener("pointerdown", (event) => grab(index, event));
    bar.addEventListener("dblclick", () => setByPointer(dragBar(widthsOf(node), index, levelWidth(widthsOf(node), index, []).left)));
    bar.addEventListener("keydown", (event) => {
      const step = event.key === "ArrowLeft" ? -1 : event.key === "ArrowRight" ? 1 : 0;
      if (!step || !editor.isEditable) return;
      event.preventDefault();
      set(dragBar(widthsOf(node), index, fitWidths(widthsOf(node))[index]! + step));
    });
    return bar;
  };

  const draw = () => {
    const wanted = Math.max(0, node.childCount - 1);
    while (bars.length > wanted) bars.pop()!.remove();
    while (bars.length < wanted) {
      const bar = barAt(bars.length);
      bars.push(bar);
      dom.append(bar);
    }
    show(widthsOf(node));
  };
  draw();

  return {
    dom,
    contentDOM: line,
    update(next) {
      if (next.type !== node.type) return false;
      node = next;
      draw();
      return true;
    },
    // The frame and its bars are this view's own; only the columns' content is the document's.
    ignoreMutation: (mutation) => mutation.type !== "selection" && !line.contains(mutation.target),
    stopEvent: (event) => (event.target as Element | null)?.closest?.(".lx-md-columns-bar") != null,
  };
};
