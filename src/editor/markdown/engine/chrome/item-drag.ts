/**
 * Moving a block or list item by pointer drag (block-controls.tsx's grip, and
 * list-folds.ts's bullet: a list item is dragged by its bullet, not by a grip
 * of its own). The drag is ProseMirror transactions, not native drag and
 * drop, so it behaves the same in WebKit. Without a move of more than 4 px a
 * press and release is a click, which the caller decides what it means. A
 * block selected together with others (block-selection.ts) takes them along,
 * and the ghost shows them all.
 *
 * A list item drops at a level of any list tree of the document, not only
 * among its siblings or in its own list: the pointer's height picks the place
 * between two items of whichever list is there and its sideways
 * move from where the item was picks the depth (a sibling of an item above,
 * or the first child of the item before it), and the drop line starts at the
 * left edge of the depth it shows (list-relocate.ts).
 */
import type { EditorView } from "@tiptap/pm/view";
import { moveBlockTo, selectedGroup } from "../block-moves";
import { BlockSelection, selectedBlocks } from "../block-selection";
import { childStart, dropOptions, itemsToMove, listRows, relocateItems, rootListPositions, type Destination, type MovedItems } from "../list-relocate";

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
  let drop: Drop | null = null;
  dragging.add(view);

  const move = (event: PointerEvent) => {
    if (!ghost && Math.hypot(event.clientX - start.clientX, event.clientY - start.clientY) < DRAG_THRESHOLD) return;
    if (!ghost) frame?.setAttribute("data-lx-item-dragging", "");
    ghost ??= createGhost(draggedElements(view, target));
    ghost.style.transform = `translate(${event.clientX + 12}px, ${event.clientY - 8}px)`;
    drop = target.kind === "item" ? levelDropAt(view, target, start, event, line) : dropAt(view, target, event.clientY, line);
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
    if (drop && "destination" in drop) {
      const transaction = relocateItems(view.state, drop.moved, drop.destination, true);
      if (transaction) view.dispatch(transaction);
    } else if (drop) {
      moveBlockTo(view.state, view.dispatch.bind(view), target.position, drop.position, drop.after);
    }
    view.focus();
    finish(true);
  };
  window.addEventListener("pointermove", move);
  window.addEventListener("pointerup", end);
  window.addEventListener("pointercancel", end);
}

type Drop = { position: number; after: boolean } | { destination: Destination; moved: MovedItems };

/**
 * What the drag carries on screen: every block selected together with the
 * pressed one, when it is one of them (as `moveBlockTo` moves them all), else
 * the pressed block alone.
 */
function draggedElements(view: EditorView, target: DragTarget): HTMLElement[] {
  const { selection } = view.state;
  if (!(selection instanceof BlockSelection) || target.position < selection.from || target.position >= selection.to) return [target.element];
  if (!view.state.doc.resolve(target.position).sameParent(selection.$from)) return [target.element];
  const elements: HTMLElement[] = [];
  for (const { pos } of selectedBlocks(selection) ?? []) {
    const dom = view.nodeDOM(pos);
    if (dom instanceof HTMLElement) elements.push(dom);
  }
  return elements.length ? elements : [target.element];
}

/** A copy of a dragged block, set in the block's own type. */
function copyOf(element: HTMLElement): HTMLElement {
  const copy = element.cloneNode(true) as HTMLElement;
  const style = getComputedStyle(element);
  copy.removeAttribute("id");
  copy.style.color = style.color;
  // Every text block keeps the metrics it has in place (a list item's
  // paragraphs, a heading's size), whatever the scope outside the surface says.
  // eslint-disable-next-line lingui/no-unlocalized-strings -- a DOM selector
  const TEXT = "p, h1, h2, h3, h4, h5, h6, li, pre, code";
  const sources = [element, ...element.querySelectorAll<HTMLElement>(TEXT)];
  const copies = [copy, ...copy.querySelectorAll<HTMLElement>(TEXT)];
  sources.forEach((source, index) => {
    const target = copies[index];
    if (!target) return;
    const computed = source === element ? style : getComputedStyle(source);
    target.style.fontSize = computed.fontSize;
    target.style.lineHeight = computed.lineHeight;
    target.style.fontFamily = computed.fontFamily;
    target.style.fontWeight = computed.fontWeight;
  });
  return copy;
}

/** A floating copy of the dragged blocks, one card holding them in their order, as wide as the first. */
function createGhost(elements: readonly HTMLElement[]): HTMLElement {
  const copies = elements.map(copyOf);
  let ghost = copies[0]!;
  if (copies.length > 1) {
    ghost = document.createElement("div");
    ghost.append(...copies);
  }
  ghost.classList.add("lx-md-drag-ghost");
  ghost.style.width = `${elements[0]!.getBoundingClientRect().width}px`;
  // Wrap it in the editor's scopes so the blocks keep their look outside the surface.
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
function dropAt(view: EditorView, target: DragTarget, y: number, line: HTMLElement): Drop | null {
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

/** Used where a nested row has none to measure by: one level of indent, in pixels. */
const DEFAULT_STEP = 28;

/**
 * Where the dragged item lands for a pointer at `event`: the place between two items of any top-level list of the
 * document nearest the pointer's height (so an item can leave its list for another), at the depth whose left edge is
 * nearest the item's own, moved by the pointer's sideways travel. Draws the drop line at that place, from that
 * depth's left edge.
 */
function levelDropAt(view: EditorView, target: DragTarget, start: { clientX: number }, event: PointerEvent, line: HTMLElement): Drop | null {
  const { doc } = view.state;
  const moved = itemsToMove(view.state, target.position, selectedGroup(view.state));
  const movedList = doc.nodeAt(moved.listPos);
  if (!movedList) {
    line.hidden = true;
    return null;
  }
  const from = childStart(moved.listPos, movedList, moved.first);
  const to = childStart(moved.listPos, movedList, moved.last + 1);
  type Outline = { rows: ReturnType<typeof listRows>; rects: (DOMRect | null)[]; rect: DOMRect };
  const outlines: Outline[] = [];
  for (const rootPos of rootListPositions(doc)) {
    const element = view.nodeDOM(rootPos) as HTMLElement | null;
    if (!element) continue;
    const rect = element.getBoundingClientRect();
    if (event.clientY < rect.top - 8 || event.clientY > rect.bottom + 12) continue;
    const rows = listRows(doc, rootPos);
    outlines.push({ rows, rect, rects: rows.map((row) => (view.nodeDOM(row.pos) as HTMLElement | null)?.getBoundingClientRect() ?? null) });
  }
  const shownIn = (outline: Outline, index: number) => !!outline.rects[index] && outline.rects[index]!.height > 0;
  let best: { y: number; outline: Outline; boundary: ReturnType<typeof dropOptions>[number] } | null = null;
  for (const outline of outlines) {
    const { rows, rects, rect } = outline;
    const shown = (index: number) => shownIn(outline, index);
    /** The height of the line between row `at` and the visible row after it (or the end of the outline). */
    const heightAfter = (at: number) => {
      for (let index = at + 1; index < rows.length; index += 1) if (shown(index)) return rects[index]!.top;
      return at < 0 ? rect.top : rect.bottom;
    };
    for (const boundary of dropOptions(rows, { from, to }, (index) => !shown(index))) {
      if (!boundary.levels.length || (boundary.row >= 0 && !shown(boundary.row))) continue;
      const y = heightAfter(boundary.row);
      if (!best || Math.abs(y - event.clientY) < Math.abs(best.y - event.clientY)) best = { y, outline, boundary };
    }
  }
  if (!best) {
    line.hidden = true;
    return null;
  }
  const { rows, rects, rect: rootRect } = best.outline;
  const nested = rows.findIndex((row, index) => row.depth === 1 && shownIn(best!.outline, row.parent) && shownIn(best!.outline, index));
  const step = nested < 0 ? DEFAULT_STEP : rects[nested]!.left - rects[rows[nested]!.parent]!.left;
  const previous = best.boundary.previous;
  const leftOf = (depth: number) => {
    if (previous < 0) return rootRect.left;
    let row = rows[previous]!;
    if (depth > row.depth) return rects[previous]!.left + step;
    while (row.depth > depth) row = rows[row.parent]!;
    return rects[rows.indexOf(row)]!.left;
  };
  const wanted = (target.element.getBoundingClientRect().left) + (event.clientX - start.clientX);
  let level = best.boundary.levels[0]!;
  for (const candidate of best.boundary.levels) {
    if (Math.abs(leftOf(candidate.depth) - wanted) < Math.abs(leftOf(level.depth) - wanted)) level = candidate;
  }
  const left = leftOf(level.depth);
  line.hidden = false;
  line.style.top = `${best.y - 1}px`;
  line.style.left = `${left}px`;
  line.style.width = `${Math.max(0, rootRect.right - left)}px`;
  return { destination: level.destination, moved };
}
