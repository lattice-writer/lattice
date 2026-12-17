/**
 * Moving list items to any level of their list tree (R-BLK-19): the drop of a dragged item (chrome/item-drag.ts)
 * and Tab on the first item of a list that follows another list. Where an item can go is a row of the outline
 * ({@link listRows}) and a nesting depth: after the row before it, as a sibling of that row or of one of its
 * ancestors, or as the row's first child ({@link dropOptions}). {@link relocateItems} then moves the items in one
 * transaction, so a fold on a moved item goes with it (list-folds.ts).
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { Fragment, type Node as PmNode, type NodeType } from "@tiptap/pm/model";
import { NodeSelection, Selection, TextSelection, type EditorState, type Transaction } from "@tiptap/pm/state";
import { BlockSelection, selectBlocks } from "./block-selection";
import { isItem, isList, listFoldsKey, type FoldMeta } from "./list-fold-model";

const boxed = (items: Fragment) => {
  let every = true;
  items.forEach((item) => { every &&= item.type.name === "taskItem"; });
  return every;
};

/** The type a list of `list`'s kind (numbered or not) takes holding `items`. */
export function fittingType(list: PmNode, items: Fragment): NodeType {
  const { nodes } = list.type.schema;
  if (list.type === nodes.orderedList) return list.type;
  return boxed(items) ? nodes.taskList! : nodes.bulletList!;
}

/** The list at `pos` takes the type its items give it: an unordered list is a task list exactly while every item has a box. */
export function fit(transaction: Transaction, pos: number): void {
  const list = transaction.doc.nodeAt(pos);
  if (!list || !isList(list)) return;
  const type = fittingType(list, list.content);
  if (type !== list.type) transaction.setNodeMarkup(pos, type, list.attrs);
}

/** A task list about to take items without a box becomes a plain list first: its schema holds only task items. */
export function widen(transaction: Transaction, pos: number, incoming: Fragment): void {
  const list = transaction.doc.nodeAt(pos)!;
  const { bulletList, taskList } = list.type.schema.nodes;
  if (list.type === taskList && !boxed(incoming)) transaction.setNodeMarkup(pos, bulletList, list.attrs);
}

/** Children `first` up to `end` of `list`; Fragment's own `cutByIndex` is internal to ProseMirror and missing from its types. */
export function itemsBetween(list: PmNode, first: number, end: number): Fragment {
  const items: PmNode[] = [];
  for (let index = first; index < end; index += 1) items.push(list.child(index));
  return Fragment.fromArray(items);
}

export function childStart(listPos: number, list: PmNode, index: number): number {
  let pos = listPos + 1;
  for (let child = 0; child < index; child += 1) pos += list.child(child).nodeSize;
  return pos;
}

/** One item of an outline, in document order. */
export type Row = { pos: number; depth: number; listPos: number; index: number; parent: number; node: PmNode };

/** Every item of the top-level list at `rootPos` and of the lists nested in them, in document order. */
export function listRows(doc: PmNode, rootPos: number): Row[] {
  const rows: Row[] = [];
  const walk = (listPos: number, list: PmNode, depth: number, parent: number) => {
    let itemPos = listPos + 1;
    list.forEach((item, _offset, index) => {
      const row = rows.push({ pos: itemPos, depth, listPos, index, parent, node: item }) - 1;
      let childPos = itemPos + 1;
      item.forEach((child) => {
        if (isList(child)) walk(childPos, child, depth + 1, row);
        childPos += child.nodeSize;
      });
      itemPos += item.nodeSize;
    });
  };
  const root = doc.nodeAt(rootPos);
  if (root && isList(root)) walk(rootPos, root, 0, -1);
  return rows;
}

/** The top-level list around `pos`: the outermost list on the way up that no list item holds. */
export function rootListPos(doc: PmNode, pos: number): number | null {
  const $pos = doc.resolve(pos);
  for (let depth = 1; depth <= $pos.depth; depth += 1) {
    if (isList($pos.node(depth)) && !isItem($pos.node(depth - 1))) return $pos.before(depth);
  }
  const node = doc.nodeAt(pos);
  return node && isList(node) ? pos : null;
}

/** Where moved items go: before child `index` of the list at `listPos`, or at the end of the item at `itemPos` as its children, ahead of the children it has unless `end`. */
export type Destination = { kind: "slot"; listPos: number; index: number } | { kind: "under"; itemPos: number; end?: boolean };

/** Adjacent children `first`…`last` of the list at `listPos`. */
export type MovedItems = { listPos: number; first: number; last: number };

/** One place between two rows, with every depth an item dropped there may take; `previous` is the row it follows, or -1. */
export type Boundary = { row: number; previous: number; levels: { depth: number; destination: Destination }[] };

/**
 * The places `moved` (a run of siblings, taken out of the outline first) may be dropped: one boundary after each row
 * (and one before the first), each with the depths that keep the rows after it in place. At a depth the item is the
 * next sibling of the nearest row at or above that depth, and at one more than that row's depth its first child.
 * Rows `hidden` (inside a folded item) are not places to drop, and a folded item takes no first child.
 */
export function dropOptions(rows: readonly Row[], moved: { from: number; to: number }, hidden: (index: number) => boolean = () => false): Boundary[] {
  const kept = (index: number) => (rows[index]!.pos < moved.from || rows[index]!.pos >= moved.to) && !hidden(index);
  const boundaries: Boundary[] = [];
  for (let at = -1; at < rows.length; at += 1) {
    let before = -1;
    for (let index = at; index >= 0; index -= 1) if (kept(index)) { before = index; break; }
    let after = -1;
    for (let index = at + 1; index < rows.length; index += 1) if (kept(index)) { after = index; break; }
    const levels: Boundary["levels"] = [];
    if (before < 0) {
      if (after >= 0) levels.push({ depth: 0, destination: { kind: "slot", listPos: rows[after]!.listPos, index: rows[after]!.index } });
    } else {
      const previous = rows[before]!;
      const lowest = after < 0 ? 0 : rows[after]!.depth;
      const folded = before + 1 < rows.length && rows[before + 1]!.parent === before && hidden(before + 1);
      for (let depth = lowest; depth <= previous.depth + (folded ? 0 : 1); depth += 1) {
        if (depth === previous.depth + 1) {
          levels.push({ depth, destination: { kind: "under", itemPos: previous.pos } });
          continue;
        }
        let ancestor = previous;
        while (ancestor.depth > depth) ancestor = rows[ancestor.parent]!;
        levels.push({ depth, destination: { kind: "slot", listPos: ancestor.listPos, index: ancestor.index + 1 } });
      }
    }
    boundaries.push({ row: at, previous: before, levels });
  }
  return boundaries;
}

/** The siblings a drag of the item at `position` moves: the items selected together when it is one of them, else it alone. */
export function itemsToMove(state: EditorState, position: number, group: { parent: PmNode; parentStart: number; first: number; last: number } | null): MovedItems {
  const $at = state.doc.resolve(position);
  const index = $at.index();
  const listPos = $at.before();
  if (group && group.parent === $at.parent && group.parentStart === $at.start() && group.first <= index && index <= group.last) {
    return { listPos, first: group.first, last: group.last };
  }
  return { listPos, first: index, last: index };
}

/**
 * Move the items to `destination` in one transaction, or null where that is where they already are. A list left
 * without items goes with them; the lists that took or lost items take the type their items give them. Moved items
 * stay selected when `selectMoved`, else the selection goes with the text it was in.
 */
export function relocateItems(state: EditorState, moved: MovedItems, destination: Destination, selectMoved: boolean): Transaction | null {
  const { doc } = state;
  const list = doc.nodeAt(moved.listPos)!;
  const items = itemsBetween(list, moved.first, moved.last + 1);
  const from = childStart(moved.listPos, list, moved.first);
  const to = from + items.size;
  let slot: { listPos: number; index: number } | null = null;
  let wrapAt = -1;
  if (destination.kind === "slot") {
    slot = destination;
  } else {
    const host = doc.nodeAt(destination.itemPos)!;
    const tail = host.lastChild;
    const hostEnd = destination.itemPos + host.nodeSize - 1;
    if (tail && isList(tail)) slot = { listPos: hostEnd - tail.nodeSize, index: destination.end ? tail.childCount : 0 };
    else wrapAt = hostEnd;
  }
  if (slot && slot.listPos === moved.listPos && slot.index >= moved.first && slot.index <= moved.last + 1) return null;
  if ((slot ? slot.listPos : wrapAt) >= from && (slot ? slot.listPos : wrapAt) < to) return null;
  const whole = moved.first === 0 && moved.last === list.childCount - 1;
  const insertAt = slot ? childStart(slot.listPos, doc.nodeAt(slot.listPos)!, slot.index) : wrapAt;
  const transaction = state.tr;
  if (whole) transaction.delete(moved.listPos, moved.listPos + list.nodeSize);
  else transaction.delete(from, to);
  const at = transaction.mapping.map(insertAt, 1);
  let target: number;
  if (slot) {
    target = transaction.mapping.map(slot.listPos, 1);
    widen(transaction, target, items);
    transaction.insert(at, items);
  } else {
    target = at;
    transaction.insert(at, fittingType(list, items).create(null, items));
  }
  fit(transaction, target);
  if (!whole) fit(transaction, transaction.mapping.map(moved.listPos, 1));
  const start = at + (slot ? 0 : 1);
  transaction.setMeta(listFoldsKey, { moved: { from, to, insertAt: start } } satisfies FoldMeta);
  const { selection } = state;
  if (selectMoved && moved.first === moved.last) {
    transaction.setSelection(NodeSelection.create(transaction.doc, start));
  } else if (selection instanceof BlockSelection) {
    const base = start + (selection.from - from);
    transaction.setSelection(selectBlocks(transaction.doc, base, base + (selection.to - selection.from)) ?? Selection.near(transaction.doc.resolve(base)));
  } else if (selection instanceof NodeSelection) {
    transaction.setSelection(NodeSelection.create(transaction.doc, selection.from + start - from));
  } else {
    const inside = (position: number) => position >= from && position <= to;
    const shift = start - from;
    const anchor = inside(selection.anchor) ? selection.anchor + shift : transaction.mapping.map(selection.anchor);
    const head = inside(selection.head) ? selection.head + shift : transaction.mapping.map(selection.head);
    transaction.setSelection(TextSelection.create(transaction.doc, anchor, head));
  }
  return transaction.scrollIntoView();
}
