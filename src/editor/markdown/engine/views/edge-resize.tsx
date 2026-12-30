/**
 * Resizing a block by its edges: the one drag that images (R-BLK-3), rendered
 * previews (R-BLK-5) and embedded pages (R-BLK-16) share. The box follows the
 * pointer, and its new size is handed over once, when the drag ends.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
/* eslint-disable react-refresh/only-export-components -- the drag and the bars that start it belong together */
import { useReducer, type PointerEvent as ReactPointerEvent, type RefObject } from "react";
import type { Editor } from "@tiptap/react";
import { flushPendingEdit } from "../host-history";
import { leaveRestingSource } from "../resting-source";
import "./edge-resize.css";

type ResizeEdge = "left" | "right" | "bottom";

/** A size in whole CSS pixels, the edge it is dragged by and the width it started from; `fullLine` once the box is as wide as its line. */
type DraggedSize = { edge: ResizeEdge; width: number; height: number; from: number; fullLine: boolean };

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

/** ⌘Z right after a drag is the resize's, so the text takes the focus when it was elsewhere (the page in a frame, a toolbar). */
export function takeFocus(editor: Editor) {
  if (editor.view.hasFocus()) return;
  leaveRestingSource(editor.view);
  editor.view.focus();
}

/** Publish a finished gesture on its own, so one undo takes back just it; `write` says whether it went in. */
export function commitGesture(editor: Editor, write: () => boolean): void {
  flushPendingEdit(editor);
  if (!write()) return;
  flushPendingEdit(editor);
  takeFocus(editor);
}

/**
 * Follow a press that drags an edge, until its release. The pressed element
 * keeps the pointer, and the resize cursor stays on. `finish` hears whether the
 * press was released; a drag the system takes away (a gesture, the window
 * losing the pointer) was not.
 */
export function followResize(event: ReactPointerEvent<HTMLElement>, axis: "width" | "height", move: (event: PointerEvent) => void, finish: (released: boolean) => void) {
  event.preventDefault();
  event.stopPropagation();
  // The bar keeps the pointer over an iframe, whose page would otherwise take the moves and the release.
  event.currentTarget.setPointerCapture(event.pointerId);
  // The resize cursor stays on while the pointer is off the edge it pulls.
  const surface = event.currentTarget.closest<HTMLElement>(".lx-md-editor");
  surface?.setAttribute("data-edge-resize", axis);
  const end = (endEvent: PointerEvent) => {
    window.removeEventListener("pointermove", move);
    window.removeEventListener("pointerup", end);
    window.removeEventListener("pointercancel", end);
    surface?.removeAttribute("data-edge-resize");
    finish(endEvent.type === "pointerup");
  };
  window.addEventListener("pointermove", move);
  window.addEventListener("pointerup", end);
  window.addEventListener("pointercancel", end);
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
    const { clientX: startX, clientY: startY } = event;
    const start = element.getBoundingClientRect();
    const available = lineWidth(element);
    let latest: DraggedSize | null = null;
    followResize(event, edge === "bottom" ? "height" : "width", (moveEvent) => {
      const outward = (moveEvent.clientX - startX) * (edge === "left" ? -1 : 1) * (centered ? 2 : 1);
      const width = edge === "bottom" ? start.width : Math.min(available, Math.max(minWidth, start.width + outward));
      const height = edge === "bottom" ? start.height + moveEvent.clientY - startY : start.height * (width / start.width);
      latest = { edge, width: Math.round(width), height: Math.round(Math.max(MIN_HEIGHT, height)), from: start.width, fullLine: width >= available };
      setDragged(latest);
    }, (released) => {
      setDragged(null);
      // A drag that was not released leaves the size as it was.
      if (!released || !latest) return;
      const changed = edge === "bottom" ? latest.height !== Math.round(start.height) : latest.width !== Math.round(start.width);
      if (!changed) return;
      onResize(latest);
      takeFocus(editor);
    });
  };
  return { dragged, grab };
}

/** The bars that start a drag: one on each side, and one at the bottom of a box with a height of its own. */
export function ResizeHandles({ onGrab, onReset, bottom = false, sides = true }: {
  onGrab: (edge: ResizeEdge, event: ReactPointerEvent<HTMLElement>) => void;
  /** A double-click on a side bar. */
  onReset?: () => void;
  bottom?: boolean;
  /** False for a row's item, whose width the row's bars set. */
  sides?: boolean;
}) {
  const edges: ResizeEdge[] = [...(sides ? ["left", "right"] as const : []), ...(bottom ? ["bottom"] as const : [])];
  return edges.map((edge) => (
    <span key={edge} className="lx-md-resize-handle" data-side={edge} onPointerDown={(event) => onGrab(edge, event)} onDoubleClick={edge === "bottom" ? undefined : onReset} aria-hidden="true" />
  ));
}
