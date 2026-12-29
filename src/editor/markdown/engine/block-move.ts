/**
 * Moving a run of sibling blocks or list items to any place of the document
 * (the drop of a drag, chrome/item-drag.ts): into or out of list items,
 * quotes, callouts and folds. Items dropped among items follow
 * list-relocate.ts; anything else goes into a gap between two blocks, where
 * items become a list of their own.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { Fragment, type Node as PmNode } from "@tiptap/pm/model";
import { NodeSelection, Selection, type EditorState, type Transaction } from "@tiptap/pm/state";
import { canJoin } from "@tiptap/pm/transform";
import { selectBlocks } from "./block-selection";
import { selectedGroup } from "./block-moves";
import { isList, listFoldsKey, type FoldMeta } from "./list-fold-model";
import { emptiedRange } from "./containers";
import { fittingType, relocateItems, widen, type Destination } from "./list-relocate";
import { readsAt } from "./nested-read";

/** Frontmatter is frontmatter only as the file's first bytes, so it stays there and nothing goes above it. */
export const isFrontmatter = (node: PmNode | null): boolean => node?.type.name === "latticeRawBlock" && node.attrs.kind === "frontmatter";

/** Adjacent children `first`…`last` of the node holding position `from` (the start of child `first`). */
export type Run = { from: number; to: number; first: number; last: number };

export type Drop = Destination | { kind: "gap"; pos: number };

/** The transaction meta naming the nodes a move carried, for the source to move their own bytes (source-move.ts). */
export const BLOCK_MOVE = "latticeBlockMove";

/** The transaction meta of a copy: the nodes copied and their copies, for the source to repeat their own bytes. */
export const BLOCK_COPY = "latticeBlockCopy";
export type Copied = { originals: readonly PmNode[]; copies: readonly PmNode[] };

/** A node built again: the source tells a copy from what it was copied from by object. */
export const freshNode = (node: PmNode): PmNode => node.type.schema.nodeFromJSON(node.toJSON());

/** The siblings a drag of the node at `position` carries: the blocks selected together when it is one of them, else it alone. */
export function runAt(state: EditorState, position: number): Run {
  const $at = state.doc.resolve(position);
  const index = $at.index();
  const selected = selectedGroup(state);
  const together = selected && selected.parent === $at.parent && selected.parentStart === $at.start() && selected.first <= index && index <= selected.last;
  const first = together ? selected.first : index;
  const last = together ? selected.last : index;
  let from = $at.start();
  for (let child = 0; child < first; child += 1) from += $at.parent.child(child).nodeSize;
  let to = from;
  for (let child = first; child <= last; child += 1) to += $at.parent.child(child).nodeSize;
  return { from, to, first, last };
}

export const childrenOf = (parent: PmNode, first: number, last: number) => {
  const nodes: PmNode[] = [];
  for (let index = first; index <= last; index += 1) nodes.push(parent.child(index));
  return nodes;
};

/**
 * Whether Markdown reads the two lists as one when they stand side by side: the
 * same bullet or number delimiter; a checklist is a bulleted list.
 */
export const sameListKind = (a: PmNode, b: PmNode): boolean => a.type.name === "orderedList"
  ? b.type.name === "orderedList" && a.attrs.delimiter === b.attrs.delimiter
  : b.type.name !== "orderedList" && a.attrs.bullet === b.attrs.bullet;

/** Two lists of one kind that a move left side by side read as one list in Markdown, so they become one. */
export function joinListsAt(transaction: Transaction, pos: number): void {
  const { nodeBefore, nodeAfter } = transaction.doc.resolve(pos);
  if (!nodeBefore || !nodeAfter || !isList(nodeBefore) || !isList(nodeAfter) || !sameListKind(nodeBefore, nodeAfter)) return;
  // A checklist's schema holds only task items, so it becomes plain before it can take, or join, items without a box.
  if (nodeBefore.type !== nodeAfter.type) {
    widen(transaction, pos - nodeBefore.nodeSize, nodeAfter.content);
    widen(transaction, pos, nodeBefore.content);
  }
  if (canJoin(transaction.doc, pos)) transaction.join(pos);
}

/** Joins the lists a move left side by side at `seams`, and keeps the moved blocks' folds on them. */
function joinSeams(transaction: Transaction, seams: readonly number[]): void {
  const steps = transaction.steps.length;
  // The later join first, so the earlier position still holds.
  for (const seam of [...new Set(seams)].sort((a, b) => b - a)) joinListsAt(transaction, transaction.mapping.slice(steps).map(seam));
  const { moved } = transaction.getMeta(listFoldsKey) as FoldMeta;
  // Mapped from inside the first moved node: a join at its start takes that node's opening, never its items.
  const insertAt = transaction.mapping.slice(steps).map(moved!.insertAt + 1) - 1;
  transaction.setMeta(listFoldsKey, { moved: { ...moved!, insertAt } } satisfies FoldMeta);
}

/**
 * The move of `run` to `drop` as one transaction, or null where nothing would
 * change or the place cannot hold it. With `copy` the run stays and a copy of
 * it lands at `drop`.
 */
export function moveRun(state: EditorState, run: Run, drop: Drop, copy = false): Transaction | null {
  const { doc } = state;
  const $from = doc.resolve(run.from);
  const parent = $from.parent;
  const nodes = childrenOf(parent, run.first, run.last);
  const items = isList(parent);
  if (isFrontmatter(nodes[0]!) || (drop.kind === "gap" && drop.pos === 0 && isFrontmatter(doc.firstChild))) return null;
  // Items were read inside their list, so they read anywhere; anything else may only read on the page.
  if (drop.kind === "gap" && !items && !readsAt(doc, nodes, drop.pos)) return null;
  if (copy && drop.kind === "gap") return copyToGap(state, parent, nodes, drop.pos);
  if (drop.kind !== "gap") {
    // A whole list dragged among items joins their level as its own items.
    const list = !items && nodes.length === 1 && isList(nodes[0]!) ? nodes[0]! : null;
    if (!items && !list) return null;
    const moved = list ? { listPos: run.from, first: 0, last: list.childCount - 1 } : { listPos: $from.before(), first: run.first, last: run.last };
    const source = doc.nodeAt(moved.listPos)!;
    const originals = list ? childrenOf(list, 0, list.childCount - 1) : nodes;
    const copies = copy ? originals.map(freshNode) : null;
    const transaction = relocateItems(state, moved, drop, true, copies ? Fragment.fromArray(copies) : undefined);
    if (!transaction) return null;
    if (copies) return transaction.setMeta(BLOCK_COPY, { originals, copies } satisfies Copied);
    // A list that left whole may have stood between two of one kind.
    if (moved.first === 0 && moved.last === source.childCount - 1) {
      const gone = emptiedRange(doc, moved.listPos, moved.listPos + source.nodeSize);
      joinSeams(transaction, [transaction.mapping.map(gone.from)]);
    }
    return transaction.setMeta(BLOCK_MOVE, originals);
  }
  const listPos = items ? $from.before() : -1;
  const whole = items && run.first === 0 && run.last === parent.childCount - 1;
  // Items leaving their list take it along, or a list of their own.
  const from = whole ? listPos : run.from;
  const to = whole ? listPos + parent.nodeSize : run.to;
  const out = emptiedRange(doc, from, to);
  const widened = out.from !== from;
  // Where a container goes with its only block, the places just outside it unwrap the block, so they move it.
  if (widened ? drop.pos > out.from && drop.pos < out.to : drop.pos >= from && drop.pos <= to) return null;
  const content = !items ? Fragment.fromArray(nodes) : whole ? Fragment.from(parent) : Fragment.from(fittingType(parent, Fragment.fromArray(nodes)).create(parent.attrs, nodes));
  const $drop = doc.resolve(drop.pos);
  if (!$drop.parent.canReplace($drop.index(), $drop.index(), content)) return null;
  const $out = doc.resolve(out.from);
  const past = $out.index() + (whole || widened ? 1 : nodes.length);
  // A block that was all a footnote held leaves it an empty line, so its mark still has a note.
  const left = $out.parent.canReplace($out.index(), past, Fragment.empty) ? Fragment.empty : Fragment.from(state.schema.nodes.paragraph!.create());
  if (!$out.parent.canReplace($out.index(), past, left)) return null;
  const transaction = state.tr.replaceWith(out.from, out.to, left);
  const at = transaction.mapping.map(drop.pos, 1);
  transaction.insert(at, content);
  const inside = items ? at + 1 : at;
  transaction.setMeta(listFoldsKey, { moved: { from: run.from, to: run.to, insertAt: inside } } satisfies FoldMeta);
  const steps = transaction.steps.length;
  joinSeams(transaction, [transaction.mapping.map(out.from), at + content.size, at]);
  const landed = transaction.mapping.slice(steps).map(inside);
  const end = landed + (items ? nodes.reduce((size, node) => size + node.nodeSize, 0) : content.size);
  const selection = nodes.length === 1 ? NodeSelection.create(transaction.doc, landed) : selectBlocks(transaction.doc, landed, end) ?? Selection.near(transaction.doc.resolve(landed));
  return transaction.setSelection(selection).setMeta(BLOCK_MOVE, nodes).scrollIntoView();
}

/** A copy of the run in the gap at `pos`; copied items go into a list of their own. */
function copyToGap(state: EditorState, parent: PmNode, originals: readonly PmNode[], pos: number): Transaction | null {
  const copies = originals.map(freshNode);
  const items = isList(parent);
  const content = items ? Fragment.from(fittingType(parent, Fragment.fromArray(copies)).create(parent.attrs, copies)) : Fragment.fromArray(copies);
  const $drop = state.doc.resolve(pos);
  if (!$drop.parent.canReplace($drop.index(), $drop.index(), content)) return null;
  const transaction = state.tr.insert(pos, content);
  const inside = items ? pos + 1 : pos;
  const steps = transaction.steps.length;
  // The later seam first, so the earlier position still holds.
  joinListsAt(transaction, pos + content.size);
  joinListsAt(transaction, pos);
  return selectCopies(transaction, transaction.mapping.slice(steps).map(inside + 1) - 1, copies).setMeta(BLOCK_COPY, { originals, copies } satisfies Copied);
}

/** Select the copies that start at `at`. */
export function selectCopies(transaction: Transaction, at: number, copies: readonly PmNode[]): Transaction {
  const end = at + copies.reduce((size, node) => size + node.nodeSize, 0);
  const selection = copies.length === 1 ? NodeSelection.create(transaction.doc, at) : selectBlocks(transaction.doc, at, end) ?? Selection.near(transaction.doc.resolve(at));
  return transaction.setSelection(selection).scrollIntoView();
}

/** An image dragged out of a line of text lands as a paragraph of its own; with `copy` the line keeps it too. */
export function moveInlineImage(state: EditorState, position: number, gap: number, copy = false): Transaction | null {
  const image = state.doc.nodeAt(position);
  if (!image) return null;
  const paragraph = state.schema.nodes.paragraph!.create(null, image);
  const $gap = state.doc.resolve(gap);
  if (gap === 0 && isFrontmatter(state.doc.firstChild)) return null;
  if (!$gap.parent.canReplaceWith($gap.index(), $gap.index(), paragraph.type)) return null;
  const transaction = copy ? state.tr : state.tr.delete(position, position + image.nodeSize);
  const at = transaction.mapping.map(gap, 1);
  transaction.insert(at, paragraph);
  return transaction.setSelection(NodeSelection.create(transaction.doc, at + 1)).scrollIntoView();
}
