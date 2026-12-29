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
import type { DragTarget } from "./item-drag";

/** How far inside an edge a drop beside it is meant; outside it only just, where a drag from the margin passes. */
const INSIDE = 26;
const OUTSIDE = 4;
/** A press that has not gone this far sideways is a vertical drag, however near an edge it began (a bullet, a grip). */
const SIDEWAYS = 16;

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

/**
 * The blocks holding height `y` that have sides of their own, outermost first:
 * the page's block, then whatever stands inside its list items, quotes,
 * callouts and folds. An item's own line has none: its sides are the list's.
 * A row of columns ends the walk, its columns being what has sides.
 */
function blocksAtHeight(view: EditorView, y: number): Box[] {
  const found: Box[] = [];
  let block = childAtHeight(view, view.state.doc, 0, y);
  while (block) {
    found.push(block);
    const { node, pos } = block;
    if (isList(node)) {
      const item = childAtHeight(view, node, pos + 1, y);
      const inner = item && childAtHeight(view, item.node, item.pos + 1, y);
      block = inner && inner.pos > item.pos + 1 ? inner : null;
    } else block = isContainer(node) ? childAtHeight(view, node, pos + 1, y) : null;
  }
  return found;
}

export function columnSlot(view: EditorView, target: DragTarget, from: number, x: number, y: number, copy: boolean): ColumnSlot | null {
  if (zoomedPos(view.state) !== null || Math.abs(x - from) < SIDEWAYS) return null;
  // The innermost block whose edge the pointer is at; further out, the edge of what holds it.
  for (const block of blocksAtHeight(view, y).reverse()) {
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
    const beside: Beside = { pos, side };
    if (!moveBeside(view.state, carriedBy(view.state, target), beside, () => null, copy)) return null;
    return { beside, x: side === "left" ? rect.left - 2 : rect.right + 2, top, height };
  }
  return null;
}

export function dropColumnSlot(state: EditorState, target: DragTarget, slot: ColumnSlot, ratioOf: RatioOf, copy: boolean): Transaction | null {
  return moveBeside(state, carriedBy(state, target), slot.beside, ratioOf, copy);
}
