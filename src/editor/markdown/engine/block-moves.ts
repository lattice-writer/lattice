/**
 * Moving blocks in the visual engine (spec R-FMT-15, R-FMT-16, R-BLK-19):
 * the block around the caret, the selected list items, or the blocks a box
 * selected together (block-selection.ts), move one step up or down (a drag's
 * drop is block-move.ts's). A list item moves among its siblings, never
 * taking the whole list along at an edge and never joining two lists; where
 * the host folds lists (list-folds.ts), at the edge of a nested list it steps
 * into the neighbouring parent's nested list, staying within its top-level
 * list. A moved block keeps its bytes (the round-trip core writes an
 * unchanged node from its source) and stays selected when it was.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import type { Node as PmNode, ResolvedPos } from "@tiptap/pm/model";
import { NodeSelection, type EditorState, type Transaction } from "@tiptap/pm/state";
import { BlockSelection } from "./block-selection";
import { childOffset, isItem, isList } from "./list-fold-model";
import { finishMove, relocateItems, type Destination } from "./list-relocate";

type Dispatch = ((transaction: Transaction) => void) | undefined;

/** The run of siblings to move: list items the selection touches, or the top-level block around it. */
type Group = { parent: PmNode; parentStart: number; first: number; last: number; depth: number };

function listItemDepth($position: ResolvedPos): number {
  for (let depth = $position.depth; depth > 0; depth -= 1) {
    if (isItem($position.node(depth))) return depth;
  }
  return -1;
}

export function selectedGroup(state: EditorState): Group | null {
  const { selection } = state;
  if (selection instanceof BlockSelection) {
    const { $from, $to } = selection;
    return { parent: $from.parent, parentStart: $from.start(), first: $from.index(), last: $to.index() - 1, depth: $from.depth };
  }
  if (selection instanceof NodeSelection && selection.node.isBlock) {
    const $at = state.doc.resolve(selection.from);
    const index = $at.index();
    return { parent: $at.parent, parentStart: $at.start(), first: index, last: index, depth: $at.depth };
  }
  const itemDepth = listItemDepth(selection.$from);
  if (itemDepth > 0) {
    const listDepth = itemDepth - 1;
    const $from = selection.$from;
    const $to = selection.$to;
    // A selection that leaves the list moves nothing: lists never move whole at their edges.
    if ($to.depth < itemDepth || $to.node(listDepth) !== $from.node(listDepth)) return null;
    return { parent: $from.node(listDepth), parentStart: $from.start(listDepth), first: $from.index(listDepth), last: $to.index(listDepth), depth: listDepth };
  }
  const $from = selection.$from;
  if ($from.depth < 1) return null;
  const index = $from.index(0);
  return { parent: state.doc, parentStart: 0, first: index, last: index, depth: 0 };
}

/**
 * Move children `first`…`last` of the parent at `parentStart` so they sit
 * before child `target` (or at the end when `target` is the child count),
 * keeping the selection on what moved.
 */
function moveChildren(state: EditorState, group: Group, target: number): Transaction | null {
  const { parent, parentStart, first, last } = group;
  if (target >= first && target <= last + 1) return null;
  const from = parentStart + childOffset(parent, first);
  const to = parentStart + childOffset(parent, last + 1);
  const moved = parent.slice(from - parentStart, to - parentStart).content;
  const transaction = state.tr.delete(from, to);
  const insertAt = parentStart + childOffset(parent, target) - (target > last ? to - from : 0);
  transaction.insert(insertAt, moved);
  return finishMove(transaction, state.selection, { from, to, insertAt });
}

/**
 * Past the edge of a nested list, the items move to the same depth in the
 * neighbouring parent (the outline's own step): up, they become the last
 * children of the previous sibling of their parent; down, the first children
 * of its next sibling. A parent with no neighbour, or a top-level list, moves
 * nothing, so an item never leaves its top-level list (R-BLK-19).
 */
function moveToNeighbouringParent(state: EditorState, group: Group, direction: -1 | 1): Transaction | null {
  const { $from } = state.selection;
  const { parent: list, parentStart, first, last, depth } = group;
  if (!isList(list) || depth < 2 || !isItem($from.node(depth - 1))) return null;
  const outer = $from.node(depth - 2);
  const neighbourIndex = $from.index(depth - 2) + direction;
  const neighbour = outer.maybeChild(neighbourIndex);
  if (!neighbour || !isItem(neighbour)) return null;
  const neighbourPos = $from.start(depth - 2) + childOffset(outer, neighbourIndex);
  let destination: Destination = { kind: "under", itemPos: neighbourPos, keepListStyle: true };
  neighbour.forEach((child, offset) => {
    if (!isList(child) || (direction > 0 && destination.kind === "slot")) return;
    destination = { kind: "slot", listPos: neighbourPos + 1 + offset, index: direction < 0 ? child.childCount : 0 };
  });
  // As for a drag, widen a checklist before it takes a plain item and refit the list left behind.
  return relocateItems(state, { listPos: parentStart - 1, first, last }, destination, false);
}

/** Move the current block (or the selected list items) one step up or down; `outline` lets list items cross into the neighbouring parent. */
function moveBlock(state: EditorState, dispatch: Dispatch, direction: -1 | 1, outline: boolean): boolean {
  const group = selectedGroup(state);
  if (!group) return false;
  const target = direction < 0 ? group.first - 1 : group.last + 2;
  const atEdge = target < 0 || target > group.parent.childCount;
  const transaction = atEdge ? outline && moveToNeighbouringParent(state, group, direction) : moveChildren(state, group, target);
  if (!transaction) return false;
  dispatch?.(transaction);
  return true;
}

export const moveBlockUp = (state: EditorState, dispatch: Dispatch, outline = false) => moveBlock(state, dispatch, -1, outline);
export const moveBlockDown = (state: EditorState, dispatch: Dispatch, outline = false) => moveBlock(state, dispatch, 1, outline);
