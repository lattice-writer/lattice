/**
 * A row of columns as Markdown: a one-row HTML table whose cells hold ordinary
 * Markdown, parted from the tags by blank lines so that GitHub reads it.
 * `valign="top"` keeps a short column at the top there.
 *
 *     <table><tr>
 *     <td valign="top" width="49%">
 *
 *     …
 *
 *     </td>
 *     </tr></table>
 *
 * Only that shape with two to four cells, each with a percentage width, is a
 * row of columns. Any other table stays the HTML it is.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import type { RootContent } from "mdast";
import { ROW_MAX } from "./media-row";
import { end, start } from "./source-slices";

/* eslint-disable lingui/no-unlocalized-strings -- HTML written into the document */
export const TABLE_OPEN = "<table><tr>";
export const TABLE_CLOSE = "</tr></table>";
export const CELL_CLOSE = "</td>";
export const cellOpen = (width: number): string => `<td valign="top" width="${width}%">`;
/* eslint-enable lingui/no-unlocalized-strings */

// eslint-disable-next-line lingui/no-unlocalized-strings -- regular expression source
const CELL = `<td((?:\\s+(?:valign\\s*=\\s*"top"|width\\s*=\\s*"\\d{1,3}%"))+)\\s*>`;
const FIRST = new RegExp(`^<table>\\s*<tr>\\s*${CELL}\\s*$`, "i");
const NEXT = new RegExp(`^</td>\\s*${CELL}\\s*$`, "i");
const LAST = /^<\/td>\s*<\/tr>\s*<\/table>\s*$/i;
const WIDTH = /width\s*=\s*"(\d{1,3})%"/i;

/** A cell's width, and its body: the siblings `first`…`last` (exclusive) and the source between its tags. */
export type Cell = { width: number; first: number; last: number; inner: [number, number] };
export type ColumnsRange = { to: number; last: number; cells: Cell[] };

/** Table tags that are not a whole table of their own would end or split the row they stand in. */
export function strays(html: string): boolean {
  const rest = html.replace(/<table[\s>][\s\S]*<\/table\s*>/gi, "");
  return /<\/?(?:table|tr|td)(?=[\s/>])/i.test(rest);
}

const tagged = (html: string, tag: RegExp): number => html.match(tag)?.length ?? 0;

/** The row of columns opening at `children[index]`, or null. */
export function columnsRange(children: readonly RootContent[], index: number): ColumnsRange | null {
  const open = children[index]!;
  let tag = open.type === "html" ? FIRST.exec(open.value) : null;
  if (!tag) return null;
  const cells: Cell[] = [];
  let opening = index;
  // The HTML of a table inside the cell, gathered while its tags are not all closed.
  let inner = "";
  for (let at = index + 1; at < children.length; at += 1) {
    const child = children[at]!;
    if (child.type !== "html") continue;
    const next = inner ? null : NEXT.exec(child.value);
    const closing = !inner && LAST.test(child.value);
    if (!next && !closing) {
      // A blank line splits a table into several blocks, whose rows and cells are its own until it closes.
      inner += `${child.value}\n`;
      if (tagged(inner, /<table(?=[\s/>])/gi) > tagged(inner, /<\/table\s*>/gi)) continue;
      if (strays(inner)) return null;
      inner = "";
      continue;
    }
    const width = Number(WIDTH.exec(tag![1]!)?.[1]);
    if (!width) return null;
    // The tags' own offsets: a body is what stands between the `>` of one and the `</` of the next.
    cells.push({ width, first: opening + 1, last: at, inner: [end(children[opening]!)!, start(child)!] });
    if (closing) return cells.length >= 2 && cells.length <= ROW_MAX ? { to: end(child)!, last: at, cells } : null;
    tag = next;
    opening = at;
  }
  return null;
}
