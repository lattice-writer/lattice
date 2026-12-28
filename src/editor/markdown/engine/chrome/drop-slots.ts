/**
 * Where a drag (item-drag.ts) may land, measured on screen: the gaps between
 * blocks at every level a block can stand (the page, an item after its own
 * line, a quote, a callout, a fold), and the places between list items at
 * every depth (list-relocate.ts). A slot's left edge is its level.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import type { Node as PmNode } from "@tiptap/pm/model";
import type { EditorView } from "@tiptap/pm/view";
import { isContainer, type Drop, type Run } from "../block-move";
import { isItem, isList } from "../list-fold-model";
import { dropOptions, listRows, rootListPositions } from "../list-relocate";

export type Slot = { y: number; left: number; right: number; drop: Drop };

/** Used where a nested row has none to measure by: one level of indent, in pixels. */
const DEFAULT_STEP = 28;
/** Slots this close in height are the same place at different levels, and the pointer's sideways move picks among them. */
const SAME_LINE = 8;

const holdsBlocks = (node: PmNode) => isItem(node) || isContainer(node);

const shownBox = (view: EditorView, pos: number): DOMRect | null => {
  const element = view.nodeDOM(pos);
  const rect = element instanceof HTMLElement ? element.getBoundingClientRect() : null;
  return rect && rect.height > 0 ? rect : null;
};

/**
 * The gaps between blocks. `lists` is whether items or a whole list are moving:
 * those go between items by their own rules, and a gap beside a list would make
 * two lists that Markdown reads as one.
 */
export function gapSlots(view: EditorView, moved: Run, lists: boolean): Slot[] {
  const slots: Slot[] = [];
  const surface = view.dom.getBoundingClientRect();
  const style = getComputedStyle(view.dom);
  const page = { left: surface.left + (parseFloat(style.paddingLeft) || 0), right: surface.right - (parseFloat(style.paddingRight) || 0) };

  const walk = (node: PmNode, start: number, isPage: boolean) => {
    const children: { node: PmNode; pos: number; box: DOMRect | null }[] = [];
    node.forEach((child, offset) => children.push({ node: child, pos: start + offset, box: shownBox(view, start + offset) }));
    const first = isItem(node) ? 1 : 0;
    const edges = isPage ? page : children[0]?.box;
    if (edges && !(lists && isItem(node))) {
      for (let index = first; index <= children.length; index += 1) {
        const before = children[index - 1];
        const after = children[index];
        const pos = after ? after.pos : start + node.content.size;
        const y = before?.box ? before.box.bottom : after?.box?.top;
        if (y === undefined || (pos > moved.from && pos < moved.to)) continue;
        if (lists && ((before && isList(before.node)) || (after && isList(after.node)))) continue;
        slots.push({ y, left: edges.left, right: edges.right, drop: { kind: "gap", pos } });
      }
    }
    for (const child of children) if (child.box) enter(child.node, child.pos);
  };
  const enter = (node: PmNode, pos: number) => {
    if (pos >= moved.from && pos < moved.to) return;
    if (holdsBlocks(node)) walk(node, pos + 1, false);
    else if (isList(node)) node.forEach((item, offset) => { if (shownBox(view, pos + 1 + offset)) enter(item, pos + 1 + offset); });
  };
  walk(view.state.doc, 0, true);
  return slots;
}

/** The places between list items of every list, at each depth the rows around allow. */
export function itemSlots(view: EditorView, moved: Run): Slot[] {
  const { doc } = view.state;
  const slots: Slot[] = [];
  for (const rootPos of rootListPositions(doc)) {
    const element = view.nodeDOM(rootPos) as HTMLElement | null;
    const rootRect = element?.getBoundingClientRect();
    if (!rootRect || rootRect.height === 0) continue;
    const rows = listRows(doc, rootPos);
    const rects = rows.map((row) => shownBox(view, row.pos));
    const nested = rows.findIndex((row, index) => row.depth === 1 && rects[row.parent] && rects[index]);
    const step = nested < 0 ? DEFAULT_STEP : rects[nested]!.left - rects[rows[nested]!.parent]!.left;
    /** The height of the line between row `at` and the visible row after it (or the end of the outline). */
    const heightAfter = (at: number) => {
      for (let index = at + 1; index < rows.length; index += 1) if (rects[index]) return rects[index]!.top;
      return at < 0 ? rootRect.top : rootRect.bottom;
    };
    for (const boundary of dropOptions(rows, moved, (index) => !rects[index])) {
      if (boundary.row >= 0 && !rects[boundary.row]) continue;
      const { previous } = boundary;
      const leftOf = (depth: number) => {
        if (previous < 0) return rootRect.left;
        let row = rows[previous]!;
        if (depth > row.depth) return rects[previous]!.left + step;
        while (row.depth > depth) row = rows[row.parent]!;
        return rects[rows.indexOf(row)]!.left;
      };
      for (const level of boundary.levels) {
        slots.push({ y: heightAfter(boundary.row), left: leftOf(level.depth), right: rootRect.right, drop: level.destination });
      }
    }
  }
  return slots;
}

/** The slot nearest the pointer's height, at the level nearest the left edge the dragged block has been moved to. */
export function pickSlot(slots: readonly Slot[], y: number, left: number): Slot | null {
  let nearest: Slot | null = null;
  for (const slot of slots) if (!nearest || Math.abs(slot.y - y) < Math.abs(nearest.y - y)) nearest = slot;
  if (!nearest) return null;
  let best = nearest;
  for (const slot of slots) if (Math.abs(slot.y - nearest.y) <= SAME_LINE && Math.abs(slot.left - left) < Math.abs(best.left - left)) best = slot;
  return best;
}
