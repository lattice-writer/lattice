/**
 * Where a block's content starts in its source, past the syntax that opens it,
 * so source-map.ts looks for the block's text there and not in a fence or a tag.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import type { Node as PmNode } from "@tiptap/pm/model";
import { TABLE_OPEN } from "./columns-source";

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
