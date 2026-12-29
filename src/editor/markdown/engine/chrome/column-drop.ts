/**
 * Where a dragged block may stand beside another: by the left or right edge of
 * a block of the page, a callout or a fold, or of a column, which gives its row
 * one more column (item-drag.ts draws the upright drop line there). Pictures
 * beside pictures are media-drop.ts's, which keeps them one line of tags.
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
import { zoomedPos } from "../list-zoom";
import type { RatioOf } from "../media-move";
import type { DragTarget } from "./item-drag";

/** How far inside an edge a drop beside it is meant; outside it only just, where a drag from the margin passes. */
const INSIDE = 26;
const OUTSIDE = 4;

export type ColumnSlot = { beside: Beside; x: number; top: number; height: number };

const carriedBy = (state: EditorState, target: DragTarget): Carried =>
  target.kind === "media" ? { kind: "media", place: { pos: target.position, index: target.index } }
    : target.kind === "image" ? { kind: "image", pos: target.position }
      : { kind: "run", run: runAt(state, target.position) };

type Box = { node: PmNode; pos: number; element: HTMLElement; rect: DOMRect };

/** The block holding height `y`, looking into callouts and folds but no quote or list, whose sides are their own. */
function blockAtHeight(view: EditorView, parent: PmNode, start: number, y: number): Box | null {
  let found: Box | null = null;
  parent.forEach((node, offset) => {
    if (found) return;
    const pos = start + offset;
    const element = view.nodeDOM(pos);
    if (!(element instanceof HTMLElement)) return;
    const rect = element.getBoundingClientRect();
    if (rect.height > 0 && y >= rect.top && y <= rect.bottom) found = { node, pos, element, rect };
  });
  const block = found as Box | null;
  if (!block || block.node.type.name !== "latticeComponent" || !isContainer(block.node)) return block;
  return blockAtHeight(view, block.node, block.pos + 1, y) ?? block;
}

export function columnSlot(view: EditorView, target: DragTarget, x: number, y: number, copy: boolean): ColumnSlot | null {
  if (zoomedPos(view.state) !== null) return null;
  const block = blockAtHeight(view, view.state.doc, 0, y);
  if (!block) return null;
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
  if (!side) return null;
  const beside: Beside = { pos, side };
  if (!moveBeside(view.state, carriedBy(view.state, target), beside, () => null, copy)) return null;
  return { beside, x: side === "left" ? rect.left - 2 : rect.right + 2, top, height };
}

export function dropColumnSlot(state: EditorState, target: DragTarget, slot: ColumnSlot, ratioOf: RatioOf, copy: boolean): Transaction | null {
  return moveBeside(state, carriedBy(state, target), slot.beside, ratioOf, copy);
}
