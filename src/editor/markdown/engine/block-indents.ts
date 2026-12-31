/**
 * The indent before a block's first line, where it belongs to the block and
 * not to the gap before it, which a save replaces after an edit.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import type { BlockRange } from "./markdown-to-document";

/** Move that indent into each of `ranges`, whose positions index into `text`. */
export function keepBlockIndents(ranges: BlockRange[], text: string): BlockRange[] {
  for (const range of ranges) {
    // mdast starts at the fence marker, but CommonMark strips the spaces
    // before it from every code line. They belong to the block, not the
    // gap that gets put back after the changed blocks have been verified.
    if (range.json.type !== "codeBlock" || !range.json.attrs?.fence) continue;
    const line = text.lastIndexOf("\n", range.from - 1) + 1;
    if (line < range.from) {
      range.json.attrs.fenceIndent = text.slice(line, range.from);
      range.from = line;
    }
  }
  return ranges;
}
