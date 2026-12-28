/**
 * Resizing a block by its edges: the one drag that images (R-BLK-3), rendered
 * previews (R-BLK-5) and embedded pages (R-BLK-16) share. The box follows the
 * pointer, and its new size is handed over once, when the drag ends.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
/* eslint-disable react-refresh/only-export-components -- the drag and the bars that start it belong together */
import { useReducer, type PointerEvent as ReactPointerEvent, type RefObject } from "react";
import type { Node as PmNode } from "@tiptap/pm/model";
import { NodeSelection, TextSelection } from "@tiptap/pm/state";
import type { Editor } from "@tiptap/react";
import "./edge-resize.css";

type ResizeEdge = "left" | "right" | "bottom";

/** A size in whole CSS pixels, and the edge it is dragged by; `fullLine` once the box is as wide as its line allows. */
type DraggedSize = { edge: ResizeEdge; width: number; height: number; fullLine: boolean };

const MIN_HEIGHT = 48;

/**
 * The width a box may be given: its line's, inside the padding. A box is
 * drawn no wider (`max-width: 100%`), so a width past it would only be a
 * stretch of the drag that changes nothing on screen.
 */
function lineWidth(box: HTMLElement): number {
  for (let line = box.parentElement; line; line = line.parentElement) {
    const style = getComputedStyle(line);
    if (style.display.startsWith("inline")) continue;
    const width = line.clientWidth - (parseFloat(style.paddingLeft) || 0) - (parseFloat(style.paddingRight) || 0);
    return width > 0 ? width : Number.POSITIVE_INFINITY;
  }
  return Number.POSITIVE_INFINITY;
}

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
 * ⌘Z right after a drag is the resize's, so the text takes the focus when it
 * was elsewhere (the page in a frame, a toolbar). A caret resting in an HTML
 * block's source, as in a file that opens with one, would open that block; it
 * moves to the first ordinary text, or selects the block where there is none.
 */
function takeFocus(editor: Editor) {
  if (editor.view.hasFocus()) return;
  const { doc, selection, tr } = editor.state;
  if (selection instanceof TextSelection && selection.$from.parent.type.name === "latticeRawBlock") {
    const text = firstText(doc);
    editor.view.dispatch(tr.setSelection(text === null
      ? NodeSelection.create(doc, selection.$from.before())
      : TextSelection.create(doc, text)));
  }
  editor.view.focus();
}

/**
 * The size `box` is being dragged to (null when it is not), and the press that
 * starts a drag. A side edge scales the height with the width; the bottom edge
 * changes the height alone.
 */
export function useEdgeResize({ editor, box, minWidth, centered, onResize }: {
  editor: Editor;
  box: RefObject<HTMLElement | null>;
  minWidth: number;
  /** A centered box grows at both sides at once, so the edge stays under the pointer. */
  centered: boolean;
  onResize: (size: DraggedSize) => void;
}) {
  const [dragged, setDragged] = useReducer((_: DraggedSize | null, next: DraggedSize | null) => next, null);
  const grab = (edge: ResizeEdge, event: ReactPointerEvent<HTMLElement>) => {
    const element = box.current;
    if (!element || event.button !== 0) return;
    event.preventDefault();
    event.stopPropagation();
    // The bar keeps the pointer over an iframe, whose page would otherwise take the moves and the release.
    event.currentTarget.setPointerCapture(event.pointerId);
    const { clientX: startX, clientY: startY } = event;
    const start = element.getBoundingClientRect();
    const available = lineWidth(element);
    // The resize cursor stays on while the pointer is off the edge it pulls.
    const surface = element.closest<HTMLElement>(".lx-md-editor");
    surface?.setAttribute("data-edge-resize", edge === "bottom" ? "height" : "width");
    let latest: DraggedSize | null = null;
    const move = (moveEvent: PointerEvent) => {
      const outward = (moveEvent.clientX - startX) * (edge === "left" ? -1 : 1) * (centered ? 2 : 1);
      const width = edge === "bottom" ? start.width : Math.min(available, Math.max(minWidth, start.width + outward));
      const height = edge === "bottom" ? start.height + moveEvent.clientY - startY : start.height * (width / start.width);
      latest = { edge, width: Math.round(width), height: Math.round(Math.max(MIN_HEIGHT, height)), fullLine: width >= available };
      setDragged(latest);
    };
    const end = (endEvent: PointerEvent) => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", end);
      window.removeEventListener("pointercancel", end);
      surface?.removeAttribute("data-edge-resize");
      setDragged(null);
      // A drag the system takes away (a gesture, the window losing the pointer) leaves the size as it was.
      if (endEvent.type !== "pointerup" || !latest) return;
      const changed = edge === "bottom" ? latest.height !== Math.round(start.height) : latest.width !== Math.round(start.width);
      if (!changed) return;
      onResize(latest);
      takeFocus(editor);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", end);
    window.addEventListener("pointercancel", end);
  };
  return { dragged, grab };
}

/** The bars that start a drag: one on each side, and one at the bottom of a box with a height of its own. */
export function ResizeHandles({ onGrab, bottom = false }: {
  onGrab: (edge: ResizeEdge, event: ReactPointerEvent<HTMLElement>) => void;
  bottom?: boolean;
}) {
  const edges: ResizeEdge[] = bottom ? ["left", "right", "bottom"] : ["left", "right"];
  return edges.map((edge) => (
    <span key={edge} className="lx-md-resize-handle" data-side={edge} onPointerDown={(event) => onGrab(edge, event)} aria-hidden="true" />
  ));
}
