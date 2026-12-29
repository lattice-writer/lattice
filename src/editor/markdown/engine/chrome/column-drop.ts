/**
 * Where a dragged block may stand beside another: by the left or right edge of
 * a block of the page, or of one inside a list item, quote, callout or fold, or
 * of a column, which gives its row one more column (item-drag.ts draws the
 * upright drop line there). Pictures beside pictures are media-drop.ts's, which
 * keeps them one line of tags.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import type { Node as PmNode } from "@tiptap/pm/model";
import type { EditorState, Transaction } from "@tiptap/pm/state";
import type { EditorView } from "@tiptap/pm/view";
import { runAt } from "../block-move";
import { columnAt } from "../columns-at";
import { moveBeside, type Beside, type Carried } from "../columns-edit";
import { COLUMNS } from "../columns-schema";
import { isContainer } from "../containers";
import { isList } from "../list-fold-model";
import { zoomedPos } from "../list-zoom";
import type { RatioOf } from "../media-move";
import { isRightToLeft } from "./drop-slots";
import type { DragTarget } from "./item-drag";

/** How far inside an edge a drop beside it is meant; outside it only just, where a drag from the margin passes. */
const INSIDE = 26;
const OUTSIDE = 4;
/** A press that has not gone this far sideways is a vertical drag, however near an edge it began (a bullet, a grip). */
const SIDEWAYS = 16;
/** A drag this close above the foot of a list, quote, callout or fold, at its start, means into it: half a line. */
const FOOT = 14;

export type ColumnSlot = { beside: Beside; x: number; top: number; height: number };

const carriedBy = (state: EditorState, target: DragTarget): Carried =>
  target.kind === "media" ? { kind: "media", place: { pos: target.position, index: target.index } }
    : target.kind === "image" ? { kind: "image", pos: target.position }
      : { kind: "run", run: runAt(state, target.position) };

type Box = { node: PmNode; pos: number; element: HTMLElement; rect: DOMRect };

function childAtHeight(view: EditorView, parent: PmNode, start: number, y: number): Box | null {
  let found: Box | null = null;
  parent.forEach((node, offset) => {
    if (found) return;
    const pos = start + offset;
    const element = view.nodeDOM(pos);
    if (!(element instanceof HTMLElement)) return;
    const rect = element.getBoundingClientRect();
    if (rect.height > 0 && y >= rect.top && y <= rect.bottom) found = { node, pos, element, rect };
  });
  return found;
}

/** The block at height `y` under an item's own line, which has no sides of its own. */
function belowLine(view: EditorView, item: PmNode, pos: number, y: number): Box | null {
  const inner = childAtHeight(view, item, pos + 1, y);
  return inner && inner.pos > pos + 1 ? inner : null;
}

/** Whether height `y` is on the first row of a quote, callout or fold, which is the container's own, as its grip is. */
function onFirstRow(view: EditorView, child: Box, y: number): boolean {
  if (child.node.type.name === COLUMNS) return false;
  if (!isList(child.node)) return true;
  const item = childAtHeight(view, child.node, child.pos + 1, y);
  return item?.pos === child.pos + 1 && !belowLine(view, item.node, item.pos, y);
}

/**
 * The blocks holding height `y` that have sides of their own, outermost first:
 * the page's block (zoomed into a list item, the item's), then whatever stands
 * inside its list items, quotes, callouts and folds. An item's own line has
 * none: its sides are the list's, as a container's first row's are its own. A
 * row of columns ends the walk, its columns being what has sides.
 */
function blocksAtHeight(view: EditorView, y: number): Box[] {
  const found: Box[] = [];
  const zoomed = zoomedPos(view.state);
  let block = zoomed === null ? childAtHeight(view, view.state.doc, 0, y) : belowLine(view, view.state.doc.nodeAt(zoomed)!, zoomed, y);
  while (block) {
    found.push(block);
    const { node, pos } = block;
    if (isList(node)) {
      const item = childAtHeight(view, node, pos + 1, y);
      block = item && belowLine(view, item.node, item.pos, y);
    } else if (isContainer(node)) {
      const child = childAtHeight(view, node, pos + 1, y);
      block = child && (child.pos > pos + 1 || !onFirstRow(view, child, y)) ? child : null;
    } else block = null;
  }
  return found;
}

/**
 * The lists, quotes, callouts and folds holding height `y`, those in the column
 * at `x` included: a drag at their start edge can mean a place inside them.
 */
function holdersAtHeight(view: EditorView, x: number, y: number): Box[] {
  const found: Box[] = [];
  const zoomed = zoomedPos(view.state);
  let block = zoomed === null ? childAtHeight(view, view.state.doc, 0, y) : childAtHeight(view, view.state.doc.nodeAt(zoomed)!, zoomed + 1, y);
  while (block && !block.node.isTextblock) {
    const { node, pos } = block;
    if (isList(node) || isContainer(node)) found.push(block);
    if (node.type.name === COLUMNS) {
      const column = columnAt(view, node, pos, x);
      block = column && childAtHeight(view, column.node, column.pos + 1, y);
    } else block = childAtHeight(view, node, pos + 1, y);
  }
  return found;
}

/** Whether the drag carries a list or its items, whose level a sideways drag picks. */
function carriesList(state: EditorState, target: DragTarget): boolean {
  const carried = carriedBy(state, target);
  if (carried.kind !== "run") return false;
  const parent = state.doc.resolve(carried.run.from).parent;
  return isList(parent) || isList(state.doc.nodeAt(carried.run.from)!);
}

export function columnSlot(view: EditorView, target: DragTarget, from: number, x: number, y: number, copy: boolean): ColumnSlot | null {
  if (Math.abs(x - from) < SIDEWAYS) return null;
  const start = isRightToLeft(view) ? "right" : "left";
  const holders = holdersAtHeight(view, x, y);
  const level = holders.some((holder) => isList(holder.node)) && carriesList(view.state, target);
  const blocks = blocksAtHeight(view, y);
  // The innermost block whose edge the pointer is at; further out, the edge of what holds it.
  for (let depth = blocks.length - 1; depth >= 0; depth -= 1) {
    const block = blocks[depth]!;
    let { pos, rect } = block;
    const { top, height } = block.rect;
    if (block.node.type.name === COLUMNS) {
      const column = columnAt(view, block.node, block.pos, x);
      if (!column) return null;
      pos = column.pos;
      rect = column.rect;
    }
    const inside = Math.min(INSIDE, rect.width / 3);
    const side = x >= rect.left - OUTSIDE && x <= rect.left + inside ? "left"
      : x <= rect.right + OUTSIDE && x >= rect.right - inside ? "right" : null;
    if (!side) continue;
    // A start edge is where a sideways drag picks a level: a list's items never stand beside anything there, and
    // other blocks not at the foot of a list or container, where they go into it.
    if (side === start && (level || holders.some((holder) => y > holder.rect.bottom - FOOT))) return null;
    const beside: Beside = { pos, side };
    if (!moveBeside(view.state, carriedBy(view.state, target), beside, () => null, copy)) return null;
    return { beside, x: side === "left" ? rect.left - 2 : rect.right + 2, top, height };
  }
  return null;
}

export function dropColumnSlot(state: EditorState, target: DragTarget, slot: ColumnSlot, ratioOf: RatioOf, copy: boolean): Transaction | null {
  return moveBeside(state, carriedBy(state, target), slot.beside, ratioOf, copy);
}
