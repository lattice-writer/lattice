/**
 * After any edit that takes a column away or adds one (a drag, the grip's
 * Delete, a cut), the row lays its columns out again, and a row left with one
 * column gives its blocks back to the page.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { Extension } from "@tiptap/core";
import { Plugin, type EditorState, type Transaction } from "@tiptap/pm/state";
import { joinListsAt } from "./block-move";
import { changedBlockRanges, type Range } from "./changed-ranges";
import { COLUMNS } from "./columns-schema";
import { evenWidths } from "./media-row";

export function tidyColumns(state: EditorState, ranges: readonly Range[] = [{ from: 0, to: state.doc.content.size }]): Transaction | null {
  const found = new Set<number>();
  for (const { from, to } of ranges) {
    state.doc.nodesBetween(from, Math.min(to, state.doc.content.size), (node, pos) => {
      if (node.type.name === COLUMNS && (node.childCount < 2 || node.attrs.count !== node.childCount)) found.add(pos);
      return !node.isTextblock;
    });
  }
  if (!found.size) return null;
  const stale = [...found].sort((a, b) => a - b);
  const transaction = state.tr;
  // The later rows first, so the earlier positions still hold.
  for (const pos of stale.reverse()) {
    const at = transaction.mapping.map(pos);
    const columns = transaction.doc.nodeAt(at)!;
    if (columns.childCount < 2) {
      const blocks = columns.firstChild!.content;
      transaction.replaceWith(at, at + columns.nodeSize, blocks);
      // A list that stood in the column now reads as one with a list of its kind beside it.
      joinListsAt(transaction, at + blocks.size);
      joinListsAt(transaction, at);
      continue;
    }
    // Widths the author wrote stay until a column comes or goes.
    const widths = evenWidths(Array.from({ length: columns.childCount }, () => null));
    transaction.setNodeAttribute(at, "count", columns.childCount);
    let offset = at + 1;
    columns.forEach((column, _offset, index) => {
      transaction.setNodeAttribute(offset, "width", widths[index]);
      offset += column.nodeSize;
    });
  }
  return transaction;
}

export const ColumnsTidy = Extension.create({
  name: "latticeColumnsTidy",
  addProseMirrorPlugins: () => [new Plugin({
    // Only what the edit touched is looked at: a keystroke must not cost a walk of the whole document.
    appendTransaction: (transactions, _before, state) => tidyColumns(state, transactions.flatMap((transaction, index) =>
      changedBlockRanges(transaction).map((range) => transactions.slice(index + 1).reduce(
        ({ from, to }, later) => ({ from: later.mapping.map(from, -1), to: later.mapping.map(to, 1) }), range)))),
  })],
});

