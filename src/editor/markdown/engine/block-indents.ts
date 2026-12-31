/**
 * The indent before a block's first line, where it belongs to the block and
 * not to the gap before it, which a save replaces after an edit.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { rawBlock, type BlockRange } from "./markdown-to-document";

// Of the blocks shown as source, only a list opens with one of these markers.
const LIST_MARKER = /^(?:[-+*]|\d{1,9}[.)])(?=[ \t\n]|$)/;

/** Move that indent into each of `ranges`, whose positions index into `text`. */
export function keepBlockIndents(ranges: BlockRange[], text: string): BlockRange[] {
  for (const range of ranges) {
    const { type, attrs, content } = range.json;
    const source = type === "latticeRawBlock" && attrs?.kind === "unsupported" ? content?.[0]?.text : undefined;
    // mdast starts at the fence or list marker. CommonMark strips a fence's
    // indent from every code line, and a list's later lines are written
    // relative to its own, so a list shown as source needs it in its text.
    const list = source != null && LIST_MARKER.test(source);
    if (!list && !(type === "codeBlock" && attrs?.fence)) continue;
    const line = text.lastIndexOf("\n", range.from - 1) + 1;
    if (line >= range.from) continue;
    const indent = text.slice(line, range.from);
    if (list) range.json = rawBlock("unsupported", indent + source);
    else attrs!.fenceIndent = indent;
    range.from = line;
  }
  return ranges;
}
