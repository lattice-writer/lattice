/**
 * What the pointer points at (block-controls.tsx): the innermost list
 * item row, or block inside an item, quote, callout or fold, else the
 * top-level block. The first row of a quote or callout is the container, and
 * the first row of a list that no item holds is the whole list, so every level
 * has a row to be dragged by. The controls stand in one column left of the
 * outermost block and move vertically, so only the height counts, except over
 * a row of columns, where the sideways place picks the column.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import type { Editor } from "@tiptap/core";
import type { Node as PmNode } from "@tiptap/pm/model";
import { COLUMNS } from "../columns-schema";
import { columnAt } from "../columns-at";
import { isContainer } from "../containers";
import { isItem, isList } from "../list-fold-model";
import { zoomedPos } from "../list-zoom";
import { drawsMarker } from "../task-markers";

/** A list item the pointer's height picks; `kind` is what its focus icon stands before. */
export type Row = { element: HTMLElement; position: number; kind: "bullet" | "ordered" | "task" };

/**
 * A block the controls act on: its DOM, position and kind, and `row`, the item
 * a list or item target shows the focus icon for. `column` is the outermost
 * block around it, whose edge the controls stand at.
 */
export type Target = {
  element: HTMLElement;
  position: number;
  kind: "block" | "item" | "list";
  listKind?: string;
  row?: Row;
  column: HTMLElement;
  /** In a column after the first: the controls stand in the narrow space between columns. */
  inColumns?: boolean;
};

type Found = Omit<Target, "column"> & { column?: HTMLElement };
type Box = { node: PmNode; pos: number; element: HTMLElement; rect: DOMRect; index: number };

/** A task item that draws its list's bullet or number (task-markers.ts) is a row of that list's kind; one with only its box is a task row. */
export const rowKind = (item: HTMLElement): Row["kind"] =>
  item.getAttribute("data-type") === "taskItem" && !drawsMarker(item) ? "task" : item.parentElement?.tagName === "OL" ? "ordered" : "bullet";

/**
 * The drawn child of the node at `pos` that holds height `y`, else the one
 * nearest to it: a margin between two children belongs to one of them, never
 * to the parent, whose controls would otherwise flash past on the way down.
 */
function childAt(editor: Editor, node: PmNode, pos: number, y: number): Box | null {
  let best: Box | null = null;
  let distance = Infinity;
  node.forEach((child, offset, index) => {
    const childPos = pos + 1 + offset;
    const element = editor.view.nodeDOM(childPos);
    if (!(element instanceof HTMLElement)) return;
    const rect = element.getBoundingClientRect();
    if (rect.height === 0) return;
    const away = y < rect.top ? rect.top - y : Math.max(0, y - rect.bottom);
    if (away <= distance) {
      distance = away;
      best = { node: child, pos: childPos, element, rect, index };
    }
  });
  return best;
}

function itemTarget(item: Box): Found {
  return { element: item.element, position: item.pos, kind: "item", row: { element: item.element, position: item.pos, kind: rowKind(item.element) } };
}

/** `nested` is whether an item holds the list: its first row then belongs to that row's item. */
function inList(editor: Editor, list: PmNode, pos: number, element: HTMLElement, y: number, nested: boolean, x: number): Found | null {
  const item = childAt(editor, list, pos, y);
  if (!item) return null;
  const found = inItem(editor, item, y, x);
  if (nested || item.index > 0 || found.position !== item.pos) return found;
  return { element, position: pos, kind: "list", listKind: list.type.name, row: found.row };
}

function inItem(editor: Editor, item: Box, y: number, x: number): Found {
  const child = childAt(editor, item.node, item.pos, y);
  if (!child || child.index === 0) return itemTarget(item);
  if (isList(child.node)) return inList(editor, child.node, child.pos, child.element, y, true, x) ?? itemTarget(item);
  return inBlock(editor, child.node, child.pos, child.element, y, x);
}

/**
 * The block at the pointer inside a row of columns: the pointer's sideways
 * place picks the column, and the controls stand at that block's own edge
 * (`column` on the result), in the space beside it.
 */
function inColumns(editor: Editor, node: PmNode, pos: number, y: number, x: number): Target | null {
  const column = columnAt(editor.view, node, pos, x);
  const child = column && childAt(editor, column.node, column.pos, y);
  return child ? { ...inBlock(editor, child.node, child.pos, child.element, y, x), column: child.element, inColumns: column.index > 0 } : null;
}

function inBlock(editor: Editor, node: PmNode, pos: number, element: HTMLElement, y: number, x: number): Found {
  const own: Found = { element, position: pos, kind: "block" };
  if (isList(node)) return inList(editor, node, pos, element, y, false, x) ?? own;
  if (!isContainer(node)) return own;
  const child = childAt(editor, node, pos, y);
  if (!child) return own;
  if (child.node.type.name === COLUMNS) return inColumns(editor, child.node, child.pos, y, x) ?? own;
  if (child.index > 0) return inBlock(editor, child.node, child.pos, child.element, y, x);
  if (!isList(child.node)) return own;
  // A container opening with a list: its first row is that list's first line, every later row is the list's own.
  const inner = inList(editor, child.node, child.pos, child.element, y, false, x);
  return !inner || inner.kind === "list" ? own : inner;
}

/** The top-level child of the surface under vertical position `y`, found by bisection. */
function topLevelAt(surface: HTMLElement, y: number): HTMLElement | null {
  const children = surface.children;
  let low = 0;
  let high = children.length - 1;
  while (low <= high) {
    const middle = (low + high) >> 1;
    const rect = (children[middle] as HTMLElement).getBoundingClientRect();
    if (y < rect.top) high = middle - 1;
    else if (y >= rect.bottom) low = middle + 1;
    else return children[middle] as HTMLElement;
  }
  // Between blocks: the nearer one. A rule is 1px tall and sits in 2em of
  // margin, so "the one just above" never reached it from below its line.
  const above = children[Math.max(0, Math.min(high, children.length - 1))] as HTMLElement | undefined;
  const below = children[low] as HTMLElement | undefined;
  if (!above || !below || above === below) return above ?? below ?? null;
  return below.getBoundingClientRect().top - y < y - above.getBoundingClientRect().bottom ? below : above;
}

/** The start of the top-level node containing `position`. */
function topLevelPosition(doc: PmNode, position: number): number | null {
  const $at = doc.resolve(Math.max(0, Math.min(position, doc.content.size)));
  if ($at.depth > 0) return $at.before(1);
  const index = $at.index(0);
  if (index >= doc.childCount) return null;
  let offset = 0;
  for (let child = 0; child < index; child += 1) offset += doc.child(child).nodeSize;
  return offset;
}

export function targetAt(editor: Editor, y: number, x: number): Target | null {
  const { doc } = editor.state;
  const zoomed = zoomedPos(editor.state);
  if (zoomed !== null) {
    // Zoomed into a list item (list-zoom.ts): the blocks around it are not drawn, and its first line is the
    // page's heading, which needs no controls. Only what it holds below that has anything to offer.
    const item = doc.nodeAt(zoomed);
    const child = item ? childAt(editor, item, zoomed, y) : null;
    if (!child || child.index === 0) return null;
    const found = isList(child.node)
      ? inList(editor, child.node, child.pos, child.element, y, true, x)
      : inBlock(editor, child.node, child.pos, child.element, y, x);
    return found && { ...found, column: child.element };
  }
  const block = topLevelAt(editor.view.dom, y);
  if (!block) return null;
  const position = topLevelPosition(doc, editor.view.posAtDOM(block, 0));
  const node = position === null ? null : doc.nodeAt(position);
  if (position === null || !node || isItem(node)) return null;
  if (node.type.name === COLUMNS) return inColumns(editor, node, position, y, x);
  return { column: block, ...inBlock(editor, node, position, block, y, x) };
}
