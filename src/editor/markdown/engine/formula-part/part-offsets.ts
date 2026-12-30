/**
 * Where a selection starts and ends in the Markdown source, down to the TeX of
 * a formula it takes only a piece of.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import type { Selection } from "@tiptap/pm/state";
import type { SourceMap } from "../source-map";
import { PartSelection } from "./part-selection";

export function partOffsets(selection: Selection, map: SourceMap): { from: number | null; to: number | null } {
  let from = map.positionToOffset(selection.from);
  let to = map.positionToOffset(selection.to, "before");
  if (!(selection instanceof PartSelection)) return { from, to };
  for (const part of selection.parts) {
    const end = part.pos + selection.$from.doc.nodeAt(part.pos)!.nodeSize;
    const start = map.positionToOffset(part.pos);
    const stop = map.positionToOffset(end, "before");
    // Where the source writes the TeX some other way, the formula counts whole.
    const at = start != null && stop != null ? map.text.slice(start, stop).indexOf(part.formula.tex) : -1;
    if (at < 0) continue;
    if (part.pos === selection.from) from = start! + at + part.piece.from;
    if (end === selection.to) to = start! + at + part.piece.to;
  }
  return { from, to };
}
