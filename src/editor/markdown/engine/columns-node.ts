/**
 * The nodes a row of columns is read into (columns-source.ts).
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import type { JSONContent } from "@tiptap/core";
import { COLUMN, COLUMNS } from "./columns-schema";
import type { Cell, ColumnsRange } from "./columns-source";

/** `source` is the text a top-level row's cells are kept from byte for byte; a nested row has container prefixes in it, so none is kept. */
export function columnsNode(range: ColumnsRange, body: (cell: Cell) => JSONContent[], source?: string): JSONContent {
  return {
    type: COLUMNS,
    attrs: { count: range.cells.length },
    content: range.cells.map((cell) => {
      const content = body(cell);
      return { type: COLUMN, attrs: { width: cell.width, inner: source?.slice(...cell.inner) ?? null }, content: content.length ? content : [{ type: "paragraph" }] };
    }),
  };
}
