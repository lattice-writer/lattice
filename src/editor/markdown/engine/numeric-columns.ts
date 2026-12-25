/**
 * Number columns in GFM tables, drawn only: a column the author gave no
 * alignment, whose body cells are all plain numbers of one precision, sits at
 * the end of the line in tabular figures, so its decimal points line up. The
 * file, the clipboard and the document's attributes never change.
 *
 * It errs toward leaving a column alone. Text, units, separators, leading
 * zeros, dates, mixed precision, code, inline nodes, a version or date header
 * and any merged cell all do. While the caret types in a cell, a number still
 * being written ("12.", "-") does not move the column back and forth under it.
 */
import { Extension } from "@tiptap/core";
import type { Node as PmNode } from "@tiptap/pm/model";
import { Plugin, PluginKey } from "@tiptap/pm/state";
import { Decoration, DecorationSet } from "@tiptap/pm/view";
import { changedTextRanges, topLevel } from "./changed-ranges";

const NUMBER = /^[+\-−]?(?:0|[1-9]\d*)(?:\.(\d+))?$/;
const UNFINISHED_NUMBER = /^[+\-−]?(?:(?:0|[1-9]\d*)(?:\.\d*)?)?$/;
// A one-dot version or a year.month date reads as a decimal; only its header tells.
const NOT_QUANTITIES = /版本|日期|\b(?:version|date)\b/i;

/** A cell's text, or null when it holds anything that is not plain prose text. */
function plainText(cell: PmNode): string | null {
  let plain = true;
  cell.descendants((node) => {
    if (node.isInline && (!node.isText || node.marks.some((mark) => mark.type.spec.code))) plain = false;
    return plain;
  });
  return plain ? cell.textContent.trim() : null;
}

type Cell = { node: PmNode; pos: number };

/** The table's rows as cells with their positions; null when any cell is merged, which shifts columns. */
function grid(table: PmNode, tablePos: number): Cell[][] | null {
  const rows: Cell[][] = [];
  let merged = false;
  table.forEach((row, rowOffset) => {
    const cells: Cell[] = [];
    row.forEach((node, offset) => {
      if (node.attrs.colspan > 1 || node.attrs.rowspan > 1) merged = true;
      cells.push({ node, pos: tablePos + 1 + rowOffset + 1 + offset });
    });
    rows.push(cells);
  });
  return merged ? null : rows;
}

function isNumberColumn(body: (Cell | undefined)[], caret: number): boolean {
  let filled = 0;
  let precision: number | null = null;
  for (const cell of body) {
    if (!cell) continue;
    const text = plainText(cell.node);
    if (text === null) return false;
    const typing = caret > cell.pos && caret < cell.pos + cell.node.nodeSize;
    if (text === "") continue;
    filled += 1;
    if (typing && UNFINISHED_NUMBER.test(text)) continue;
    const match = NUMBER.exec(text);
    if (!match) return false;
    const decimals = match[1]?.length ?? 0;
    if (precision !== null && decimals !== precision) return false;
    precision = decimals;
  }
  return filled >= 2;
}

function tableDecorations(table: PmNode, tablePos: number, caret: number): Decoration[] {
  const rows = grid(table, tablePos);
  if (!rows) return [];
  const [header = [], ...body] = rows;
  const align = table.attrs.align as (string | null)[] | null;
  return header.flatMap((head, column) => {
    if (align?.[column] || NOT_QUANTITIES.test(head.node.textContent)) return [];
    if (!isNumberColumn(body.map((row) => row[column]), caret)) return [];
    return rows.flatMap((row) => {
      const cell = row[column];
      return cell ? [Decoration.node(cell.pos, cell.pos + cell.node.nodeSize, { class: "lx-md-numeric-cell" })] : [];
    });
  });
}

function decorationsBetween(doc: PmNode, from: number, to: number, caret: number): Decoration[] {
  const decorations: Decoration[] = [];
  doc.nodesBetween(from, to, (node, pos) => {
    if (node.type.name !== "table") return !node.isTextblock;
    decorations.push(...tableDecorations(node, pos, caret));
    return false;
  });
  return decorations;
}

const numericColumnsKey = new PluginKey<DecorationSet>("latticeNumericColumns");

export const NumericColumns = Extension.create<{ enabled: () => boolean }>({
  name: "latticeNumericColumns",
  addOptions() {
    return { enabled: () => true };
  },
  addProseMirrorPlugins() {
    const { enabled } = this.options;
    const all = (doc: PmNode, caret: number) => DecorationSet.create(doc, enabled() ? decorationsBetween(doc, 0, doc.content.size, caret) : []);
    return [new Plugin<DecorationSet>({
      key: numericColumnsKey,
      state: {
        init: (_config, state) => all(state.doc, state.selection.head),
        apply(transaction, value, previous, state) {
          if (!transaction.docChanged && !transaction.selectionSet) return value;
          if (!enabled()) return DecorationSet.empty;
          let next = value.map(transaction.mapping, state.doc);
          // An IME's Latin letters are not the cell's text yet; the column is read again once the caret moves.
          if (transaction.getMeta("composition") !== undefined) return next;
          const { doc, selection } = state;
          // The blocks the caret left and entered are read again too: what was unfinished may now be settled.
          const before = transaction.mapping.map(previous.selection.head);
          const ranges = [
            ...(transaction.docChanged ? changedTextRanges(transaction) : []),
            topLevel(doc, before, before),
            topLevel(doc, selection.head, selection.head),
          ];
          for (const { from, to } of ranges) {
            next = next.remove(next.find(from, to)).add(doc, decorationsBetween(doc, from, to, selection.head));
          }
          return next;
        },
      },
      props: {
        decorations: (state) => numericColumnsKey.getState(state),
      },
    })];
  },
});
