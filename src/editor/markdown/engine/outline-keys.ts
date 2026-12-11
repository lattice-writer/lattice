/**
 * The outline keys that go with folding (list-folds.ts): Enter at the end of a
 * parent, and Backspace at the start of one.
 */
import type { Editor } from "@tiptap/core";
import type { Node as PmNode, NodeType } from "@tiptap/pm/model";
import { TextSelection, type EditorState } from "@tiptap/pm/state";
import { childOffset, foldedItems, hasNestedList, isItem, isList, itemAt, listFoldsKey } from "./list-fold-model";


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
  const folded = [...foldedItems(state).filter((pos) => pos !== own.pos), own.pos].sort((left, right) => left - right);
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
    const sibling = emptyItem(at.item.type);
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
export function joinIntoPrevious(editor: Editor): boolean {
  const { state } = editor;
  const { selection } = state;
  const { $from } = selection;
  if (!selection.empty || $from.parentOffset !== 0 || $from.depth < 2 || $from.parent.type.name !== "paragraph") return false;
  const depth = $from.depth - 1;
  const item = $from.node(depth);
  if (!isItem(item) || $from.index(depth) !== 0 || !hasNestedList(item)) return false;
  const itemPos = $from.before(depth);
  const folded = new Set(foldedItems(state));
  const listDepth = depth - 1;
  const list = $from.node(listDepth);
  const index = $from.index(listDepth);
  let target: { node: PmNode; pos: number } | null = null;
  let viaParent = false;
  if (index > 0) {
    const sibling = list.child(index - 1);
    target = lastVisible(sibling, $from.start(listDepth) + childOffset(list, index - 1), folded);
  } else if (listDepth > 1 && isItem($from.node(listDepth - 1))) {
    target = { node: $from.node(listDepth - 1), pos: $from.before(listDepth - 1) };
    viaParent = true;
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
  const parentIsTarget = viaParent;
  const transaction = state.tr;
  // Edits run from the end of the text backwards, so each position stays valid as written.
  if (parentIsTarget) {
    const children = lists.flatMap((nested) => {
      const items: PmNode[] = [];
      nested.forEach((child) => items.push(child));
      return items;
    });
    if (children.length) transaction.replaceWith(itemPos, itemEnd, children);
    else if (list.childCount === 1) transaction.delete($from.before(listDepth), $from.after(listDepth));
    else transaction.delete(itemPos, itemEnd);
    if (continuation.length) transaction.insert($from.before(listDepth), continuation);
  } else {
    transaction.delete(itemPos, itemEnd);
    let nestedLists: { pos: number; node: PmNode }[] = [];
    target.node.forEach((child, offset) => {
      if (isList(child)) nestedLists = [...nestedLists, { pos: target!.pos + 1 + offset, node: child }];
    });
    const children = lists.flatMap((nested) => {
      const items: PmNode[] = [];
      nested.forEach((child) => items.push(child));
      return items;
    });
    const lastList = nestedLists[nestedLists.length - 1];
    if (children.length && lastList) transaction.insert(lastList.pos + lastList.node.nodeSize - 1, children);
    else if (lists.length) transaction.insert(target.pos + target.node.nodeSize - 1, lists);
    if (continuation.length) transaction.insert(nestedLists[0]?.pos ?? target.pos + target.node.nodeSize - 1, continuation);
  }
  if (own.content.size) transaction.insert(textEnd, own.content);
  transaction.setSelection(TextSelection.create(transaction.doc, textEnd));
  editor.view.dispatch(transaction.scrollIntoView());
  return true;
}

