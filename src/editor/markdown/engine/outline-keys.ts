/**
 * The outline keys that go with folding (list-folds.ts): Enter at the end of a
 * parent, Enter at the end of an item's text above its blocks, Enter in an empty
 * item, Backspace at the start of a parent, and Backspace in an empty item.
 */
import type { Editor } from "@tiptap/core";
import { Fragment, type Node as PmNode, type NodeType, type ResolvedPos } from "@tiptap/pm/model";
import { TextSelection, type EditorState, type Transaction } from "@tiptap/pm/state";
import { CANONICAL } from "./canonical-meta";
import {
  childOffset, foldedItems, hasNestedList, isHidden, isItem, isList, itemAt, keptFolds, listFoldsActive, listFoldsKey, textOnly,
} from "./list-fold-model";
import { itemAfter } from "./list-item-styles";
import { fit, widen } from "./list-relocate";

function emptyItem(type: NodeType): PmNode | null {
  return type.createAndFill();
}

/** The caret at the end of the first textblock of an item that has nested lists, with where its items are. */
function parentAtTextEnd(state: EditorState): { item: PmNode; pos: number; depth: number } | null {
  const { selection } = state;
  const { $from } = selection;
  if (!selection.empty || $from.parent.type.name !== "paragraph" || $from.depth < 2) return null;
  const depth = $from.depth - 1;
  const item = $from.node(depth);
  if (!isItem(item) || $from.index(depth) !== 0 || !hasNestedList(item)) return null;
  return { item, pos: $from.before(depth), depth };
}

/**
 * Enter at the start or in the middle of a folded parent: the list split hands the children to the second half,
 * so that half is the one that stays folded (the first has none, and a fold it kept would be dropped, showing them).
 */
function splitFolded(editor: Editor, typeName: string): boolean {
  if (!editor.commands.splitListItem(typeName)) return false;
  const { state } = editor;
  const own = itemAt(state);
  if (!own || !hasNestedList(own.node)) return true;
  const folded = [...keptFolds(state).filter((pos) => pos !== own.pos), own.pos].sort((left, right) => left - right);
  editor.view.dispatch(state.tr.setMeta(listFoldsKey, { folded }).setMeta("addToHistory", false));
  return true;
}

/** Enter at the end of a parent: its first child when unfolded, a sibling after the subtree when folded. */
export function enterAtParentEnd(editor: Editor): boolean {
  const { state } = editor;
  const at = parentAtTextEnd(state);
  if (!at) return false;
  const folded = new Set(foldedItems(state)).has(at.pos);
  if (state.selection.$from.parentOffset !== state.selection.$from.parent.content.size) return folded && splitFolded(editor, at.item.type.name);
  let transaction = state.tr;
  if (folded) {
    const sibling = itemAfter(transaction, state.selection.$from, at.depth);
    if (!sibling) return false;
    const after = at.pos + at.item.nodeSize;
    transaction = transaction.insert(after, sibling);
    transaction.setSelection(TextSelection.create(transaction.doc, after + 2));
  } else {
    let listPos = -1;
    let list: PmNode | null = null;
    at.item.forEach((child, offset) => {
      if (!list && isList(child)) {
        list = child;
        listPos = at.pos + 1 + offset;
      }
    });
    const firstType = (list as PmNode | null)?.firstChild?.type;
    const child = firstType ? emptyItem(firstType) : null;
    if (!child || listPos < 0) return false;
    transaction = transaction.insert(listPos + 1, child);
    transaction.setSelection(TextSelection.create(transaction.doc, listPos + 3));
  }
  editor.view.dispatch(transaction.scrollIntoView());
  return true;
}

/**
 * Enter in an empty item with nothing nested: another empty item right after it, at the same level, as an outliner
 * makes one, so empty items can stand in a row; of the same type, but plain after a boxed item in a bullet or numbered
 * list (`itemAfter`). The editor's own Enter turns a top-level empty item
 * into a paragraph and lifts a nested one a level out; Shift-Tab still does both.
 */
export function enterInEmptyItem(editor: Editor): boolean {
  const { state } = editor;
  const { selection } = state;
  const { $from } = selection;
  if (!selection.empty || $from.depth < 2 || $from.parent.type.name !== "paragraph" || $from.parent.content.size) return false;
  const depth = $from.depth - 1;
  const item = $from.node(depth);
  if (!isItem(item) || item.childCount !== 1) return false;
  const transaction = state.tr;
  const sibling = itemAfter(transaction, $from, depth);
  if (!sibling) return false;
  const after = $from.after(depth);
  transaction.insert(after, sibling);
  transaction.setSelection(TextSelection.create(transaction.doc, after + 2));
  editor.view.dispatch(transaction.scrollIntoView());
  return true;
}

/**
 * Enter at the end of the text of an item that holds other blocks (an image, code, a quote) and no nested list: an
 * empty item after the whole item. The editor's own split would hand those blocks to the new item, moving the image
 * off the text it was put under.
 */
export function enterAboveItemBlocks(editor: Editor): boolean {
  const { state } = editor;
  const { selection } = state;
  const { $from } = selection;
  if (!selection.empty || $from.depth < 2 || $from.parent.type.name !== "paragraph" || $from.parentOffset !== $from.parent.content.size) return false;
  const depth = $from.depth - 1;
  const item = $from.node(depth);
  if (!isItem(item) || $from.index(depth) !== 0 || item.childCount < 2 || hasNestedList(item)) return false;
  const transaction = state.tr;
  const sibling = itemAfter(transaction, $from, depth);
  if (!sibling) return false;
  const after = $from.after(depth);
  transaction.insert(after, sibling);
  transaction.setSelection(TextSelection.create(transaction.doc, after + 2));
  editor.view.dispatch(transaction.scrollIntoView());
  return true;
}

/** The deepest last item of the visible tree under `item`, which a join at the start of the next item lands on. */
function lastVisible(item: PmNode, pos: number, folded: ReadonlySet<number>): { node: PmNode; pos: number } {
  if (folded.has(pos)) return { node: item, pos };
  let found = { node: item, pos };
  item.forEach((child, offset) => {
    if (!isList(child)) return;
    const last = child.lastChild;
    if (last) found = lastVisible(last, pos + 1 + offset + 1 + childOffset(child, child.childCount - 1), folded);
  });
  return found;
}

/** Backspace at the start of an item with children: join its text to the previous visible item, and the children follow. */
export const joinIntoPrevious = (editor: Editor): boolean => joinItemBackward(editor, hasNestedList);

/**
 * Backspace at the start of an item that `wanted` takes: join its text to the end of the line drawn above it (the
 * previous sibling's last visible item, or for a first item its parent's own line), and its children follow. The
 * editor's own Backspace lifts the item a level out instead, taking the items after it along as its children.
 */
export function joinItemBackward(editor: Editor, wanted: (item: PmNode) => boolean): boolean {
  const { state } = editor;
  const { selection } = state;
  const { $from } = selection;
  if (!selection.empty || $from.parentOffset !== 0 || $from.depth < 2 || $from.parent.type.name !== "paragraph") return false;
  const depth = $from.depth - 1;
  const item = $from.node(depth);
  if (!isItem(item) || $from.index(depth) !== 0 || !wanted(item)) return false;
  const itemPos = $from.before(depth);
  const folded = new Set(foldedItems(state));
  const listDepth = depth - 1;
  const list = $from.node(listDepth);
  const index = $from.index(listDepth);
  let target: { node: PmNode; pos: number } | null = null;
  if (index > 0) {
    const sibling = list.child(index - 1);
    target = lastVisible(sibling, $from.start(listDepth) + childOffset(list, index - 1), folded);
  } else if (listDepth > 1 && isItem($from.node(listDepth - 1))) {
    target = { node: $from.node(listDepth - 1), pos: $from.before(listDepth - 1) };
  }
  const first = target?.node.firstChild;
  if (!target || !first?.isTextblock) return true;
  const textEnd = target.pos + 1 + first.nodeSize - 1;
  const own = item.firstChild!;

  const lists: PmNode[] = [];
  const continuation: PmNode[] = [];
  item.forEach((child, offset) => {
    if (offset === 0) return;
    (isList(child) ? lists : continuation).push(child);
  });
  const itemEnd = itemPos + item.nodeSize;
  const listPos = $from.before(listDepth);
  const children = Fragment.fromArray(lists.flatMap((nested) => nested.children));
  // Joining the parent promotes the item's children in its place. Plain children cannot go into a task-only list.
  const promoted = index === 0 ? children : Fragment.empty;
  const transaction = state.tr;
  // Edits run from the end of the text backwards, so each position stays valid as written.
  if (!promoted.size && list.childCount === 1) {
    transaction.delete(listPos, $from.after(listDepth));
  } else {
    if (promoted.size) widen(transaction, listPos, promoted);
    transaction.replaceWith(itemPos, itemEnd, promoted);
    fit(transaction, listPos);
  }
  let continuationPos = listPos;
  if (index > 0) {
    const { node, pos } = target;
    const end = pos + node.nodeSize - 1;
    const nestedLists: { pos: number; node: PmNode }[] = [];
    node.forEach((child, offset) => {
      if (isList(child)) nestedLists.push({ pos: pos + 1 + offset, node: child });
    });
    const lastList = nestedLists.at(-1);
    if (children.size && lastList) {
      widen(transaction, lastList.pos, children);
      transaction.insert(lastList.pos + lastList.node.nodeSize - 1, children);
    } else if (lists.length) transaction.insert(end, lists);
    continuationPos = nestedLists[0]?.pos ?? end;
  }
  if (continuation.length) transaction.insert(continuationPos, continuation);
  if (own.content.size) transaction.insert(textEnd, own.content);
  transaction.setSelection(TextSelection.create(transaction.doc, textEnd));
  editor.view.dispatch(transaction.scrollIntoView());
  return true;
}

/** The end of the last line drawn before `pos`: the nearest textblock that ends there or earlier and no fold hides. */
function lineEndBefore(doc: PmNode, pos: number, folded: ReadonlySet<number>): number | null {
  let end: number | null = null;
  doc.nodesBetween(0, pos, (node, at) => {
    if (!node.isTextblock) return true;
    if (at + node.nodeSize <= pos && !isHidden(doc, at + 1, folded)) end = at + node.nodeSize - 1;
    return false;
  });
  return end;
}

/**
 * Backspace in an empty item with nothing nested: only that item goes (with its list when it was the list's one
 * item), and the caret goes to the end of the line drawn above it. The editor's own Backspace lifts the item a level
 * out instead and takes the items after it along as its children; in a zoom that carries them and the caret out of
 * the zoomed item, so the page shows them gone and the caret on the title.
 */
export function removeEmptyItem(editor: Editor): boolean {
  const { state } = editor;
  const { selection } = state;
  const { $from } = selection;
  if (!selection.empty || $from.depth < 3 || $from.parent.type.name !== "paragraph" || $from.parent.content.size) return false;
  const depth = $from.depth - 1;
  const item = $from.node(depth);
  if (!isItem(item) || item.childCount !== 1) return false;
  const listDepth = depth - 1;
  const alone = $from.node(listDepth).childCount === 1;
  // A list that is all its container holds stays for the editor to turn into a paragraph: no container is left empty.
  if (alone && $from.node(listDepth - 1).childCount === 1) return false;
  const from = alone ? $from.before(listDepth) : $from.before(depth);
  const to = alone ? $from.after(listDepth) : $from.after(depth);
  // Nothing above it (a list that opens the file) leaves the item to the editor, which turns it into a paragraph.
  const end = lineEndBefore(state.doc, from, new Set(foldedItems(state)));
  if (end === null) return false;
  const transaction = state.tr.delete(from, to);
  if (!alone) fit(transaction, $from.before(listDepth));
  transaction.setSelection(TextSelection.create(transaction.doc, end));
  editor.view.dispatch(transaction.scrollIntoView());
  return true;
}

/**
 * Other keymaps and a paste can remove the last plain item even when the document grows. Delete at the
 * end of a nested item can take a sibling of its parent, so check the lists around the old selection.
 */
export function refitAfterRemoval(transactions: readonly Transaction[], before: EditorState, state: EditorState): Transaction | null {
  if (before.doc === state.doc || !listFoldsActive(state) || transactions.some((tr) => tr.getMeta(CANONICAL)) || transactions.every(textOnly)) return null;
  const positions = new Set<number>();
  // A lift can replace both ends of the list wrapper. Follow the first and last items from just inside it;
  // a split can leave a list on each side, and a deleted item must not nominate its neighbour.
  const follow = (list: PmNode, pos: number, side: 1 | -1) => {
    for (const { mapping } of transactions) {
      const mapped = mapping.mapResult(pos, side);
      if (mapped.deleted) return;
      pos = mapped.pos;
    }
    const $edge = state.doc.resolve(pos);
    if ($edge.parent.type !== list.type || $edge.parent.childCount >= list.childCount) return;
    if (list.children.some((item) => item.type.name === "listItem")) positions.add($edge.before());
  };
  const visit = ($pos: ResolvedPos, stop: number) => {
    for (let depth = $pos.depth; depth > stop; depth -= 1) {
      const list = $pos.node(depth);
      if (list.type.name !== "bulletList" || list.childCount < 2) continue;
      follow(list, $pos.start(depth), 1);
      follow(list, $pos.end(depth), -1);
    }
  };
  const { $from, $to } = before.selection;
  visit($from, 0);
  visit($to, $from.sharedDepth($to.pos));
  if (!positions.size) return null;
  const transaction = state.tr;
  for (const pos of positions) fit(transaction, pos);
  // setNodeMarkup clears the marks a deletion kept for the next typed character.
  return transaction.docChanged ? transaction.setStoredMarks(state.storedMarks) : null;
}
