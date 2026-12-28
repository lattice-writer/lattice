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
import { fittingType, relocateItems, type Destination } from "./list-relocate";

/** The components whose body is ordinary blocks, which the controls and a drag may enter. */
// eslint-disable-next-line lingui/no-unlocalized-strings -- component names
const OPEN_COMPONENTS = new Set(["Callout", "Accordion", "details"]);

/** Whether `node` is a quote, callout or fold: a block holding blocks of its own. */
export const isContainer = (node: PmNode): boolean => node.type.name === "blockquote"
  || (node.type.name === "latticeComponent" && OPEN_COMPONENTS.has(String(node.attrs.name)));

/** Adjacent children `first`…`last` of the node holding position `from` (the start of child `first`). */
export type Run = { from: number; to: number; first: number; last: number };

export type Drop = Destination | { kind: "gap"; pos: number };

/** The transaction meta naming the nodes a move carried, for the source to move their own bytes (source-move.ts). */
export const BLOCK_MOVE = "latticeBlockMove";

/** The siblings a drag of the node at `position` carries: the blocks selected together when it is one of them, else it alone. */
export function runAt(state: EditorState, position: number): Run {
  const $at = state.doc.resolve(position);
  const index = $at.index();
  const selected = selectedGroup(state);
  const together = selected && selected.parent === $at.parent && selected.first <= index && index <= selected.last;
  const first = together ? selected.first : index;
  const last = together ? selected.last : index;
  let from = $at.start();
  for (let child = 0; child < first; child += 1) from += $at.parent.child(child).nodeSize;
  let to = from;
  for (let child = first; child <= last; child += 1) to += $at.parent.child(child).nodeSize;
  return { from, to, first, last };
}

const childrenOf = (parent: PmNode, first: number, last: number) => {
  const nodes: PmNode[] = [];
  for (let index = first; index <= last; index += 1) nodes.push(parent.child(index));
  return nodes;
};

/** Two lists of one kind that a move left side by side read as one list in Markdown, so they become one. */
function joinListsAt(transaction: Transaction, pos: number): void {
  const $pos = transaction.doc.resolve(pos);
  const { nodeBefore, nodeAfter } = $pos;
  if (nodeBefore && nodeAfter && isList(nodeBefore) && nodeBefore.type === nodeAfter.type && canJoin(transaction.doc, pos)) transaction.join(pos);
}

/**
 * The move of `run` to `drop` as one transaction, or null where nothing would
 * change or the place cannot hold it.
 */
export function moveRun(state: EditorState, run: Run, drop: Drop): Transaction | null {
  const { doc } = state;
  const $from = doc.resolve(run.from);
  const parent = $from.parent;
  const nodes = childrenOf(parent, run.first, run.last);
  const items = isList(parent);
  if (drop.kind !== "gap") {
    // A whole list dragged among items joins their level as its own items.
    const list = !items && nodes.length === 1 && isList(nodes[0]!) ? nodes[0]! : null;
    if (!items && !list) return null;
    const moved = list ? { listPos: run.from, first: 0, last: list.childCount - 1 } : { listPos: $from.before(), first: run.first, last: run.last };
    const transaction = relocateItems(state, moved, drop, true);
    return transaction && transaction.setMeta(BLOCK_MOVE, list ? childrenOf(list, 0, list.childCount - 1) : nodes);
  }
  const listPos = items ? $from.before() : -1;
  const whole = items && run.first === 0 && run.last === parent.childCount - 1;
  // Items leaving their list take it along, or a list of their own.
  const from = whole ? listPos : run.from;
  const to = whole ? listPos + parent.nodeSize : run.to;
  if (drop.pos >= from && drop.pos <= to) return null;
  const content = !items ? Fragment.fromArray(nodes) : whole ? Fragment.from(parent) : Fragment.from(fittingType(parent, Fragment.fromArray(nodes)).create(parent.attrs, nodes));
  const $drop = doc.resolve(drop.pos);
  if (!$drop.parent.canReplace($drop.index(), $drop.index(), content)) return null;
  const $start = doc.resolve(from);
  const emptied = whole ? $start : $from;
  if (!emptied.parent.canReplace(emptied.index(), emptied.index() + (whole ? 1 : nodes.length), Fragment.empty)) return null;
  const transaction = state.tr.delete(from, to);
  const at = transaction.mapping.map(drop.pos, 1);
  transaction.insert(at, content);
  const inside = items ? at + 1 : at;
  transaction.setMeta(listFoldsKey, { moved: { from: run.from, to: run.to, insertAt: inside } } satisfies FoldMeta);
  const steps = transaction.steps.length;
  // The later join first, so the earlier position still holds.
  const seams = [transaction.mapping.slice(0, 1).map(from), at + content.size, at];
  for (const seam of [...new Set(seams)].sort((a, b) => b - a)) joinListsAt(transaction, transaction.mapping.slice(steps).map(seam));
  const landed = transaction.mapping.slice(steps).map(inside);
  const end = landed + (items ? nodes.reduce((size, node) => size + node.nodeSize, 0) : content.size);
  const selection = nodes.length === 1 ? NodeSelection.create(transaction.doc, landed) : selectBlocks(transaction.doc, landed, end) ?? Selection.near(transaction.doc.resolve(landed));
  return transaction.setSelection(selection).setMeta(BLOCK_MOVE, nodes).scrollIntoView();
}

/** An image dragged out of a line of text lands as a paragraph of its own. */
export function moveInlineImage(state: EditorState, position: number, gap: number): Transaction | null {
  const image = state.doc.nodeAt(position);
  if (!image) return null;
  const paragraph = state.schema.nodes.paragraph!.create(null, image);
  const $gap = state.doc.resolve(gap);
  if (!$gap.parent.canReplaceWith($gap.index(), $gap.index(), paragraph.type)) return null;
  const transaction = state.tr.delete(position, position + image.nodeSize);
  const at = transaction.mapping.map(gap, 1);
  transaction.insert(at, paragraph);
  return transaction.setSelection(NodeSelection.create(transaction.doc, at + 1)).scrollIntoView();
}
