/**
 * Showing canonical Markdown, the text the host holds, in the visual editor.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { GapCursor } from "@tiptap/pm/gapcursor";
import type { Node as PmNode } from "@tiptap/pm/model";
import { NodeSelection, Selection, TextSelection } from "@tiptap/pm/state";
import type { Editor } from "@tiptap/react";
import { CANONICAL } from "./canonical-meta";
import { withPreviewSize } from "./code-languages";
import { resizeIframe, writtenSize } from "./iframe-source";
import { isItem, isList } from "./list-fold-model";
import { replayMove } from "./source-move";

/** Inserting a neighbour or splitting a nested list can change a row's
 * spacing. Its checkbox and the way the author wrote it still matter. */
function sameItemMarkup(a: PmNode, b: PmNode): boolean {
  const { blankBefore, spread } = a.attrs;
  return a.hasMarkup(b.type, { ...b.attrs, blankBefore, spread }, b.marks);
}

/** A lone row has no recorded gap. The writer can also change a fence's
 * spacing or length to keep it out of a list. Ignore those differences
 * only for positioning; the actual replacement must keep the new style. */
function sameChild(a: PmNode, b: PmNode): boolean {
  if (a.type !== b.type) return false;
  if (isItem(a) && (a.attrs.blankBefore == null || b.attrs.blankBefore == null)) return sameItemMarkup(a, b) && a.content.eq(b.content);
  if (a.type.name === "codeBlock") return a.attrs.language === b.attrs.language && a.attrs.meta === b.attrs.meta && a.content.eq(b.content);
  return a.eq(b);
}

/** Match whole siblings from both ends, never counting one in both the
 * prefix and the suffix (as when undoing a duplicate of the last row). */
function changedChildren(current: PmNode, doc: PmNode, equal: (a: PmNode, b: PmNode) => boolean = sameChild) {
  let start = 0;
  let from = 0;
  while (start < current.childCount && start < doc.childCount && equal(current.child(start), doc.child(start))) {
    from += current.child(start).nodeSize;
    start += 1;
  }
  let end = 0;
  let to = current.content.size;
  let newTo = doc.content.size;
  while (
    end < current.childCount - start && end < doc.childCount - start
    && equal(current.child(current.childCount - 1 - end), doc.child(doc.childCount - 1 - end))
  ) {
    to -= current.child(current.childCount - 1 - end).nodeSize;
    newTo -= doc.child(doc.childCount - 1 - end).nodeSize;
    end += 1;
  }
  return { start, from, to, newTo, removed: current.childCount - start - end, added: doc.childCount - start - end };
}

/** Undo toggled a checkbox or resized the same media. An iframe's size lives
 * in its source: compare both at one size so we never select another page. */
function changedInPlace(before: PmNode, after: PmNode): boolean {
  if (before.type !== after.type) return false;
  if (before.type.name === "taskItem") return before.content.eq(after.content);
  if (before.type.name === "image") {
    return before.attrs.src === after.attrs.src && before.attrs.alt === after.attrs.alt && before.attrs.title === after.attrs.title;
  }
  if (before.type.name === "codeBlock") {
    const clear = { width: null, pageWidth: null };
    return before.hasMarkup(after.type, { ...after.attrs, meta: before.attrs.meta }, after.marks)
      && withPreviewSize(before.attrs.meta, clear) === withPreviewSize(after.attrs.meta, clear)
      && before.content.eq(after.content);
  }
  if (before.attrs.kind !== "html" || !before.sameMarkup(after)) return false;
  const a = before.textContent;
  const b = after.textContent;
  // Adding a width to both would put it on opposite sides of a newly written height.
  const width = writtenSize(a, "width") || writtenSize(b, "width") ? 1 : undefined;
  const size = { width, height: 1, pageWidth: null };
  return resizeIframe(a, size) === resizeIframe(b, size);
}

/** When a list splits around a paragraph or joins its neighbour, follow
 * only the uninterrupted rows at each edge. A row matched at the start
 * cannot also stand for an identical row removed at the end. */
function listEdge(selection: NodeSelection, depth: number, parent: PmNode, change: ReturnType<typeof changedChildren>): number | null {
  const { $from, from } = selection;
  const { start, removed, added, to, newTo } = change;
  const old = $from.node(depth);
  const index = $from.index(depth);
  const row = $from.index(depth + 1);
  const left = old.child(start);
  const next = parent.child(start);
  const leading = isList(left) && isList(next) ? changedChildren(left, next).start : 0;
  if (index === start && row < leading) return from;
  if (index !== start + removed - 1) return null;
  const right = old.child(index);
  const last = parent.child(start + added - 1);
  if (!isList(right) || !isList(last)) return null;
  const count = right.childCount - row;
  if (count > last.childCount - (added === 1 ? leading : 0)) return null;
  for (let i = 1; i <= count; i += 1) {
    if (!sameChild(right.child(right.childCount - i), last.child(last.childCount - i))) return null;
  }
  return from + newTo - to;
}

/** A list is replaced whole even when only one row changed. Walk just the
 * selected node's path, keeping a child in the unchanged prefix or moving
 * it with the suffix. At a deletion don't select the new occupant. */
function selectedPosition(selection: NodeSelection, parent: PmNode): number | null {
  const { $from, from } = selection;
  for (let depth = 0; depth <= $from.depth; depth += 1) {
    const old = $from.node(depth);
    const change = changedChildren(old, parent);
    const offset = from - $from.start(depth);
    if (offset < change.from) return from;
    if (offset >= change.to) return from + change.newTo - change.to;
    const { start, removed, added } = change;
    // A keyboard step exchanges two whole siblings. Their contents and
    // sizes tell us where even an inline image inside the moved row went.
    if (removed === 2 && added === 2) {
      const a = old.child(start);
      const b = old.child(start + 1);
      if (!sameChild(a, parent.child(start + 1)) || !sameChild(b, parent.child(start))) return null;
      return from + ($from.index(depth) === start ? b.nodeSize : -a.nodeSize);
    }
    if (Math.min(removed, added) !== 1) return null;
    if (removed !== added) return depth < $from.depth ? listEdge(selection, depth, parent, change) : null;
    const before = old.child(start);
    const after = parent.child(start);
    if (depth === $from.depth) return changedInPlace(before, after) ? from : null;
    if (isItem(before)) {
      if (!sameItemMarkup(before, after) || ($from.index(depth + 1) > 0 && !before.child(0).eq(after.child(0)))) return null;
    } else if (isList(before) ? !isList(after) : !before.sameMarkup(after)) return null;
    parent = after;
  }
  return null;
}

/** Where a position goes in the new text: the replacement is whole blocks, and
 * mapping through it puts a caret after them, so an undo of typing would leave
 * the caret in the next block, even inside HTML source. Keep it in place before
 * the text that differs, move it along after, and else put it where that ends. */
function changedPosition(current: PmNode, doc: PmNode): (pos: number) => number {
  const start = current.content.findDiffStart(doc.content);
  const end = current.content.findDiffEnd(doc.content);
  if (start === null || !end) return (pos) => pos;
  // Text repeated around the change makes the two scans overlap.
  const overlap = Math.max(0, start - Math.min(end.a, end.b));
  const from = end.a + overlap;
  const to = end.b + overlap;
  return (pos) => (pos >= from ? pos + to - from : Math.min(pos, start, to));
}

/**
 * Replace the editor's document without an undo step, an update event, or a
 * publication. Only the blocks that differ are replaced, so formulas and
 * images elsewhere stay mounted when canonical text comes back.
 *
 * Keep a resized block selected: mapping to the nearest text would put
 * the caret in an HTML block's source and open it.
 */
export function replaceDocument(editor: Editor, doc: PmNode, caretAtStart = false, otherFile = false) {
  const current = editor.state.doc;
  const change = changedChildren(current, doc, (a, b) => a.eq(b));
  if (!change.removed && !change.added) return;
  const { from, to, newTo } = change;
  const transaction = editor.state.tr.replaceWith(from, to, doc.slice(from, newTo).content);
  const { selection } = editor.state;
  const replay = !caretAtStart && replayMove(current, transaction.doc);
  // Even outside the replaced range the selection might be on a copy:
  // removing the middle of three identical blocks looks like removing the last.
  if (selection instanceof NodeSelection && !caretAtStart) {
    const at = replay ? replay(selection.from) : selectedPosition(selection, transaction.doc);
    if (at !== null) transaction.setSelection(NodeSelection.create(transaction.doc, at));
    else if (transaction.selection instanceof NodeSelection) {
      // Selection.near picked a neighbouring rule or formula. The next ⌘D or Delete isn't meant for it.
      const $at = transaction.doc.resolve(transaction.mapping.map(selection.from));
      transaction.setSelection(Selection.findFrom($at, 1, true) ?? Selection.findFrom($at, -1, true) ?? new GapCursor($at));
    }
  }
  // Another file's text has no place the old selection could keep.
  if (selection instanceof TextSelection && !caretAtStart && !otherFile && !replay) {
    const move = changedPosition(current, transaction.doc);
    const $anchor = transaction.doc.resolve(move(selection.anchor));
    const $head = transaction.doc.resolve(move(selection.head));
    transaction.setSelection(TextSelection.between($anchor, $head, -1));
  }
  // A first document opens with the caret at its start, as one read at creation does.
  if (caretAtStart) transaction.setSelection(Selection.atStart(transaction.doc));
  transaction.setMeta(CANONICAL, true).setMeta("addToHistory", false).setMeta("preventUpdate", true);
  editor.view.dispatch(transaction);
}
