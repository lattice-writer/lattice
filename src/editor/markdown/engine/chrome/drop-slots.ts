/**
 * Where a drag (item-drag.ts) may land, measured on screen: the gaps between
 * blocks at every level a block can stand (the page, an item after its own
 * line, a quote, a callout, a fold), and the places between list items at
 * every depth (list-relocate.ts). A slot's starting edge is its level.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import type { Node as PmNode } from "@tiptap/pm/model";
import type { EditorView } from "@tiptap/pm/view";
import { isFrontmatter, sameListKind, type Drop, type Run } from "../block-move";
import { columnAt } from "../columns-at";
import { COLUMN, COLUMNS } from "../columns-schema";
import { isContainer } from "../containers";
import { isItem, isList } from "../list-fold-model";
import { dropOptions, listRows, rootListPositions, type Destination } from "../list-relocate";
import { readsAt } from "../nested-read";
import { zoomedPos } from "../list-zoom";

/** `start` is the edge the level begins at: the left one, or the right one in right-to-left text. */
export type Slot = { y: number; left: number; right: number; start: number; drop: Drop };

/** Used where a nested row has none to measure by: one level of indent, in pixels. */
const DEFAULT_STEP = 28;
/** Slots this close in height are the same place at different levels, and the pointer's sideways move picks among them. */
const SAME_LINE = 8;

export const isRightToLeft = (view: EditorView): boolean => getComputedStyle(view.dom).direction === "rtl";
export const startEdge = (rect: { left: number; right: number }, rtl: boolean): number => (rtl ? rect.right : rect.left);

const holdsBlocks = (node: PmNode) => isItem(node) || isContainer(node) || node.type.name === COLUMN;
/** How far inside a column its first and last drop lines are drawn. */
const COLUMN_INSET = 4;

const shownBox = (view: EditorView, pos: number): DOMRect | null => {
  const element = view.nodeDOM(pos);
  const rect = element instanceof HTMLElement ? element.getBoundingClientRect() : null;
  return rect && rect.height > 0 ? rect : null;
};

/**
 * The gaps between blocks. `list` is the list whose items, or itself, are
 * moving: those go between items by their own rules, and a gap beside a list of
 * the same kind would make two lists that Markdown reads as one. A page zoomed
 * into an item offers only the gaps inside it, and no gap is offered where
 * `carried` would open again as something else (nested-read.ts).
 */
export function gapSlots(view: EditorView, moved: Run, list: PmNode | null, x: number, keepsOut: boolean, carried: readonly PmNode[]): Slot[] {
  const slots: Slot[] = [];
  // Frontmatter has no other place, so its drag shows none.
  if (isFrontmatter(view.state.doc.nodeAt(moved.from))) return slots;
  const surface = view.dom.getBoundingClientRect();
  const style = getComputedStyle(view.dom);
  const page = { left: surface.left + (parseFloat(style.paddingLeft) || 0), right: surface.right - (parseFloat(style.paddingRight) || 0) };

  const rtl = isRightToLeft(view);
  const beside = (node: PmNode | undefined) => !!list && !!node && isList(node) && sameListKind(node, list);

  const walk = (node: PmNode, start: number, isPage: boolean) => {
    const children: { node: PmNode; pos: number; box: DOMRect | null }[] = [];
    node.forEach((child, offset) => children.push({ node: child, pos: start + offset, box: shownBox(view, start + offset) }));
    const first = isItem(node) ? 1 : 0;
    const edges = isPage ? page : children[0]?.box;
    if (edges && !(list && isItem(node))) {
      for (let index = first; index <= children.length; index += 1) {
        const before = children[index - 1];
        const after = children[index];
        const pos = after ? after.pos : start + node.content.size;
        const y = before?.box ? before.box.bottom : after?.box?.top;
        if (y === undefined || (pos > moved.from && pos < moved.to) || (pos === 0 && isFrontmatter(view.state.doc.firstChild))) continue;
        if (beside(before?.node) || beside(after?.node) || !readsAt(view.state.doc, carried, pos)) continue;
        // A column's first and last gaps share their height with the gaps around the row; set inside it, both can be aimed at.
        const inset = node.type.name !== COLUMN ? 0 : !before ? COLUMN_INSET : !after ? -COLUMN_INSET : 0;
        slots.push({ y: y + inset, left: edges.left, right: edges.right, start: startEdge(edges, rtl), drop: { kind: "gap", pos } });
      }
    }
    for (const child of children) if (child.box) enter(child.node, child.pos);
  };
  const enter = (node: PmNode, pos: number) => {
    if (pos >= moved.from && pos < moved.to) return;
    if (node.type.name === COLUMNS) {
      // The pointer's sideways place picks the column whose gaps are offered.
      const column = keepsOut ? null : columnAt(view, node, pos, x);
      if (column) enter(column.node, column.pos);
    } else if (holdsBlocks(node)) walk(node, pos + 1, false);
    else if (isList(node)) node.forEach((item, offset) => { if (shownBox(view, pos + 1 + offset)) enter(item, pos + 1 + offset); });
  };
  const zoomed = zoomedPos(view.state);
  if (zoomed === null) walk(view.state.doc, 0, true);
  else enter(view.state.doc.nodeAt(zoomed)!, zoomed);
  return slots;
}

/** The places between list items of every list, at each depth the rows around allow. */
export function itemSlots(view: EditorView, moved: Run, x: number, keepsOut: boolean): Slot[] {
  const { doc } = view.state;
  const slots: Slot[] = [];
  const rtl = isRightToLeft(view);
  const zoomed = zoomedPos(view.state);
  const shown = (destination: Destination) => {
    if (zoomed === null) return true;
    const pos = destination.kind === "slot" ? destination.listPos : destination.itemPos;
    return pos >= zoomed && pos < zoomed + doc.nodeAt(zoomed)!.nodeSize;
  };
  for (const rootPos of rootListPositions(doc)) {
    const element = view.nodeDOM(rootPos) as HTMLElement | null;
    const rootRect = element?.getBoundingClientRect();
    if (!rootRect || rootRect.height === 0) continue;
    // Lists side by side in columns share their heights: only the one the pointer is over offers places.
    if (element!.closest(".lx-md-column") && (keepsOut || x < rootRect.left - DEFAULT_STEP || x > rootRect.right)) continue;
    const rows = listRows(doc, rootPos);
    const rects = rows.map((row) => shownBox(view, row.pos));
    const nested = rows.findIndex((row, index) => row.depth === 1 && rects[row.parent] && rects[index]);
    const step = nested < 0 ? (rtl ? -DEFAULT_STEP : DEFAULT_STEP) : startEdge(rects[nested]!, rtl) - startEdge(rects[rows[nested]!.parent]!, rtl);
    /** The height of the line between row `at` and the visible row after it (or the end of the outline). */
    const heightAfter = (at: number) => {
      for (let index = at + 1; index < rows.length; index += 1) if (rects[index]) return rects[index]!.top;
      return at < 0 ? rootRect.top : rootRect.bottom;
    };
    for (const boundary of dropOptions(rows, moved, (index) => !rects[index])) {
      if (boundary.row >= 0 && !rects[boundary.row]) continue;
      const { previous } = boundary;
      const startOf = (depth: number) => {
        if (previous < 0) return startEdge(rootRect, rtl);
        let row = rows[previous]!;
        if (depth > row.depth) return startEdge(rects[previous]!, rtl) + step;
        while (row.depth > depth) row = rows[row.parent]!;
        return startEdge(rects[rows.indexOf(row)]!, rtl);
      };
      for (const level of boundary.levels) {
        if (!shown(level.destination)) continue;
        const start = startOf(level.depth);
        slots.push({ y: heightAfter(boundary.row), left: rtl ? rootRect.left : start, right: rtl ? start : rootRect.right, start, drop: level.destination });
      }
    }
  }
  return slots;
}

/** The slot nearest the pointer's height, at the level nearest the starting edge the dragged block has been moved to. */
export function pickSlot(slots: readonly Slot[], y: number, start: number): Slot | null {
  let nearest: Slot | null = null;
  for (const slot of slots) if (!nearest || Math.abs(slot.y - y) < Math.abs(nearest.y - y)) nearest = slot;
  if (!nearest) return null;
  let best = nearest;
  for (const slot of slots) if (Math.abs(slot.y - nearest.y) <= SAME_LINE && Math.abs(slot.start - start) < Math.abs(best.start - start)) best = slot;
  return best;
}
