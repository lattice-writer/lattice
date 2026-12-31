/**
 * Where a block's content starts in its source, past the syntax that opens it,
 * so source-map.ts looks for the block's text there and not in a fence or a tag.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import type { Node as PmNode } from "@tiptap/pm/model";
import { TABLE_OPEN } from "./columns-source";
import type { Segment } from "./source-map";

const CODE_FENCE = /^ {0,3}(`{3,}|~{3,})/;
const ATX_OPEN = /^ {0,3}#{1,6}(?:[ \t]+|$)/;
const FOOTNOTE_OPEN = /^ {0,3}\[\^[^\]\n]*\]:[ \t]*/;

/** Where a top-level block's content can start in its source: after its own opening syntax. */
export function startCursor(node: PmNode, source: string): number {
  switch (node.type.name) {
    case "heading":
      return node.attrs.setext ? 0 : (ATX_OPEN.exec(source)?.[0].length ?? 0);
    case "codeBlock":
      return CODE_FENCE.test(source) ? source.indexOf("\n") + 1 || source.length : 0;
    case "latticeComponent":
      return typeof node.attrs.openTag === "string" && source.startsWith(node.attrs.openTag) ? node.attrs.openTag.length : 0;
    case "latticeColumns":
      return source.startsWith(TABLE_OPEN) ? TABLE_OPEN.length : 0;
    case "latticeFootnote":
      return FOOTNOTE_OPEN.exec(source)?.[0].length ?? 0;
    default:
      return 0;
  }
}

/** CommonMark strips up to the opening fence's indent from each line.
 * Align the visible suffix with that line's end: searching for a line of
 * spaces can find the stripped prefix, or even run into the closer. */
export function indentedFenceSegments(node: PmNode, source: string): Segment[] | null {
  if (!node.content.size || !source.startsWith(" ") || !CODE_FENCE.test(source)) return null;
  const segments: Segment[] = [];
  let start = startCursor(node, source);
  let pmFrom = 1;
  for (const line of node.textContent.split("\n")) {
    const newline = source.indexOf("\n", start);
    const to = newline < 0 ? source.length : newline;
    const raw = source.slice(start, to);
    const pmTo = pmFrom + line.length;
    let from = to - line.length;
    if (!raw.endsWith(line)) {
      // A tab straddling the indent leaves virtual spaces. Only their
      // two edges have a source position, on either side of the tab.
      const tab = /^ {0,2}\t/.exec(raw)?.[0];
      if (!tab) return null;
      const rest = raw.slice(tab.length);
      const width = line.length - rest.length;
      if (width < 1 || width > 3 || line !== " ".repeat(width) + rest) return null;
      from = start + tab.length;
      segments.push({ pmFrom, pmTo: pmFrom + width, from: from - 1, to: from, exact: false });
      pmFrom += width;
    }
    segments.push({ pmFrom, pmTo, from, to, exact: true });
    pmFrom = pmTo + 1;
    start = to + 1;
  }
  return segments;
}

/** A nested block's content start, searching from `cursor`. */
export function nestedStart(node: PmNode, source: string, cursor: number): number {
  if (node.type.name === "codeBlock") {
    const fence = /(^|\n)[ \t>]*(`{3,}|~{3,})[^\n]*\n/g;
    fence.lastIndex = cursor;
    const match = fence.exec(source);
    return match && source.slice(cursor, match.index).trim() === "" ? match.index + match[0].length : cursor;
  }
  if (node.type.name === "heading" && !node.attrs.setext) {
    const marker = /#{1,6}(?:[ \t]+|$)/g;
    marker.lastIndex = cursor;
    const match = marker.exec(source);
    return match ? match.index + match[0].length : cursor;
  }
  if (node.type.name === "latticeColumn") {
    const tag = /<td[^>]*>/g;
    tag.lastIndex = cursor;
    const match = tag.exec(source);
    return match ? match.index + match[0].length : cursor;
  }
  if (node.type.name === "latticeComponent" && typeof node.attrs.openTag === "string") {
    const at = source.indexOf(node.attrs.openTag, cursor);
    return at >= 0 ? at + node.attrs.openTag.length : cursor;
  }
  return cursor;
}
