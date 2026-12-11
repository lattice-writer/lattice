/**
 * Moving a block or list item by pointer drag (block-controls.tsx's grip, and
 * list-folds.ts's bullet: a list item is dragged by its bullet, not by a grip
 * of its own). The drag is ProseMirror transactions, not native drag and
 * drop, so it behaves the same in WebKit. Without a move of more than 4 px a
 * press and release is a click, which the caller decides what it means.
 */
import type { EditorView } from "@tiptap/pm/view";
import { moveBlockTo } from "../block-moves";

/** A block the drag moves: its DOM, its position, and what kind it is. */
export type DragTarget = { element: HTMLElement; position: number; kind: "block" | "item" | "list" };

/** A press that moves less than this is a click. */
const DRAG_THRESHOLD = 4;

const dragging = new WeakSet<EditorView>();

/** Whether a drag started by `beginItemDrag` is in progress on this editor (its controls and hover stay still meanwhile). */
export function isItemDragging(view: EditorView): boolean {
  return dragging.has(view);
}

/**
 * Follow the pointer from a press at `start` until its release. `finish` hears
 * whether the release ended a drag (the block moved if it was dropped on a
 * boundary) or was a click, which moved nothing.
 */
export function beginItemDrag(view: EditorView, target: DragTarget, start: { clientX: number; clientY: number }, finish: (dragged: boolean) => void): void {
  if (dragging.has(view)) return;
  const frame = view.dom.closest<HTMLElement>(".lx-md-editor");
  const line = document.createElement("div");
  line.className = "lx-md-drop-line";
  line.hidden = true;
  document.body.append(line);
  let ghost: HTMLElement | null = null;
  let drop: { position: number; after: boolean } | null = null;
  dragging.add(view);

  const move = (event: PointerEvent) => {
    if (!ghost && Math.hypot(event.clientX - start.clientX, event.clientY - start.clientY) < DRAG_THRESHOLD) return;
    if (!ghost) frame?.setAttribute("data-lx-item-dragging", "");
    ghost ??= createGhost(target.element);
    ghost.style.transform = `translate(${event.clientX + 12}px, ${event.clientY - 8}px)`;
    drop = dropAt(view, target, event.clientY, line);
  };
  const end = () => {
    window.removeEventListener("pointermove", move);
    window.removeEventListener("pointerup", end);
    window.removeEventListener("pointercancel", end);
    dragging.delete(view);
    frame?.removeAttribute("data-lx-item-dragging");
    line.remove();
    ghost?.remove();
    if (!ghost) {
      finish(false);
      return;
    }
    if (drop) moveBlockTo(view.state, view.dispatch.bind(view), target.position, drop.position, drop.after);
    view.focus();
    finish(true);
  };
  window.addEventListener("pointermove", move);
  window.addEventListener("pointerup", end);
  window.addEventListener("pointercancel", end);
}

/** A floating copy of the dragged block, set in the block's own type. */
function createGhost(element: HTMLElement): HTMLElement {
  const rect = element.getBoundingClientRect();
  const ghost = element.cloneNode(true) as HTMLElement;
  const style = getComputedStyle(element);
  ghost.classList.add("lx-md-drag-ghost");
  ghost.removeAttribute("id");
  ghost.style.width = `${rect.width}px`;
  ghost.style.color = style.color;
  // Every text block keeps the metrics it has in place (a list item's
  // paragraphs, a heading's size), whatever the scope outside the surface says.
  // eslint-disable-next-line lingui/no-unlocalized-strings -- a DOM selector
  const TEXT = "p, h1, h2, h3, h4, h5, h6, li, pre, code";
  const sources = [element, ...element.querySelectorAll<HTMLElement>(TEXT)];
  const copies = [ghost, ...ghost.querySelectorAll<HTMLElement>(TEXT)];
  sources.forEach((source, index) => {
    const copy = copies[index];
    if (!copy) return;
    const computed = source === element ? style : getComputedStyle(source);
    copy.style.fontSize = computed.fontSize;
    copy.style.lineHeight = computed.lineHeight;
    copy.style.fontFamily = computed.fontFamily;
    copy.style.fontWeight = computed.fontWeight;
  });
  // Wrap it in the editor's scopes so the block keeps its look outside the surface.
  const scope = document.createElement("div");
  scope.className = "lx-md-editor lx-md-drag-scope";
  const surface = document.createElement("div");
  surface.className = "lx-md-surface";
  surface.append(ghost);
  scope.append(surface);
  document.body.append(scope);
  return scope;
}

/**
 * The nearest drop boundary to `y` among the dragged block's siblings: other
 * top-level blocks, or the items of its own list and the gap at the list's
 * end. Draws the drop line there.
 */
function dropAt(view: EditorView, target: DragTarget, y: number, line: HTMLElement): { position: number; after: boolean } | null {
  const { doc } = view.state;
  const $at = doc.resolve(target.position);
  const parent = $at.parent;
  const parentStart = $at.start();
  const candidates: { position: number; element: HTMLElement }[] = [];
  let offset = parentStart;
  parent.forEach((child) => {
    const element = view.nodeDOM(offset) as HTMLElement | null;
    if (element) candidates.push({ position: offset, element });
    offset += child.nodeSize;
  });
  let best: { position: number; after: boolean; edge: number } | null = null;
  const withinList = target.kind === "item";
  const listRect = withinList ? (view.nodeDOM($at.before()) as HTMLElement | null)?.getBoundingClientRect() : null;
  // A list item drops within its list and the small gap at its end, not into the following prose.
  if (listRect && (y < listRect.top - 8 || y > listRect.bottom + 12)) {
    line.hidden = true;
    return null;
  }
  for (const candidate of candidates) {
    const rect = candidate.element.getBoundingClientRect();
    for (const [edge, after] of [[rect.top, false], [rect.bottom, true]] as const) {
      const distance = Math.abs(edge - y);
      if (!best || distance < Math.abs(best.edge - y)) best = { position: candidate.position, after, edge };
    }
  }
  if (!best) {
    line.hidden = true;
    return null;
  }
  const surfaceRect = view.dom.getBoundingClientRect();
  const left = listRect ? listRect.left : surfaceRect.left + parseFloat(getComputedStyle(view.dom).paddingLeft || "0");
  const right = listRect ? listRect.right : surfaceRect.right - parseFloat(getComputedStyle(view.dom).paddingRight || "0");
  line.hidden = false;
  line.style.top = `${best.edge - 1}px`;
  line.style.left = `${left}px`;
  line.style.width = `${Math.max(0, right - left)}px`;
  return { position: best.position, after: best.after };
}
