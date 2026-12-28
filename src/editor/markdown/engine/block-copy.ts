/**
 * Copying blocks in the visual engine: ⌘D and the grip menu's Duplicate put a
 * copy of the selected blocks under them, and a drag dropped with ⌥ held
 * (chrome/item-drag.ts) puts one where it lands. Either is written by
 * repeating the blocks' own lines (source-move.ts).
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import type { Editor } from "@tiptap/core";
import { Fragment, type Node as PmNode } from "@tiptap/pm/model";
import { NodeSelection, type EditorState, type Transaction } from "@tiptap/pm/state";
import { BLOCK_COPY, BLOCK_MOVE, childrenOf, freshNode, isFrontmatter, joinListsAt, runAt, selectCopies, type Copied, type Run } from "./block-move";
import { selectedBlocks } from "./block-selection";
import { flushPendingEdit } from "./host-history";
import { isItem, isList } from "./list-fold-model";
import { rememberMove } from "./source-move";

/** A copy of the run right after it; a whole list takes copies of its items at its end, since two lists side by side are one. */
export function duplicateRun(state: EditorState, run: Run): Transaction | null {
  const parent = state.doc.resolve(run.from).parent;
  const nodes = childrenOf(parent, run.first, run.last);
  if (nodes.some(isFrontmatter)) return null;
  const list = nodes.length === 1 && isList(nodes[0]!) ? nodes[0]! : null;
  const originals = list ? childrenOf(list, 0, list.childCount - 1) : nodes;
  const copies = originals.map(freshNode);
  const at = list ? run.to - 1 : run.to;
  const transaction = state.tr.insert(at, Fragment.fromArray(copies));
  const steps = transaction.steps.length;
  // A run that begins and ends with lists of one kind would read as one list where it meets its copy.
  if (!list) joinListsAt(transaction, at);
  const landed = transaction.mapping.slice(steps).map(at + 1) - 1;
  return selectCopies(transaction, landed, copies).setMeta(BLOCK_COPY, { originals, copies } satisfies Copied);
}

/** The block a selected image on its own line stands for: an item's first line is the item. */
function lineBlock(doc: PmNode, position: number): number {
  const $at = doc.resolve(position);
  return $at.depth > 0 && $at.index() === 0 && isItem($at.parent) ? $at.before() : position;
}

/**
 * The copy of what is selected: blocks, or an image (the line it is alone on,
 * else the image within its text). Null with a caret or a text selection.
 */
function duplicateSelection(state: EditorState): Transaction | null {
  const { selection, doc } = state;
  if (selection instanceof NodeSelection && selection.node.type.name === "image") {
    const $image = doc.resolve(selection.from);
    if ($image.parent.childCount === 1) return duplicateRun(state, runAt(state, lineBlock(doc, $image.before())));
    const transaction = state.tr.insert(selection.to, freshNode(selection.node));
    return transaction.setSelection(NodeSelection.create(transaction.doc, selection.to)).scrollIntoView();
  }
  return selectedBlocks(selection) ? duplicateRun(state, runAt(state, selection.from)) : null;
}

/**
 * Dispatch a move or a copy so that the file takes it as its own lines: the
 * pending edit is written first, and this one at once, before a later edit
 * makes another document of it.
 */
export function dispatchBlocks(editor: Editor, build: (state: EditorState) => Transaction | null): boolean {
  flushPendingEdit(editor);
  const before = editor.state.doc;
  const transaction = build(editor.state);
  if (!transaction) return false;
  editor.view.dispatch(transaction);
  const moved = transaction.getMeta(BLOCK_MOVE) as readonly PmNode[] | undefined;
  const copied = transaction.getMeta(BLOCK_COPY) as Copied | undefined;
  if (moved) rememberMove(editor.state.doc, before, moved);
  if (copied) rememberMove(editor.state.doc, before, copied.originals, copied.copies);
  flushPendingEdit(editor);
  return true;
}

export const duplicateSelected = (editor: Editor): boolean => editor.isEditable && dispatchBlocks(editor, duplicateSelection);
