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
    if (start == null || stop == null) continue;
    const offsetAt = texOffsets(map.text.slice(start, stop), part.formula.tex);
    if (!offsetAt) continue;
    if (part.pos === selection.from) from = start + offsetAt(part.piece.from);
    if (end === selection.to) to = start + offsetAt(part.piece.to);
  }
  return { from, to };
}

/**
 * Where each place in `tex` stands in `source`, matched line by line: the source may end its lines with CRLF
 * or start them with a quote's or a list's marks. Null when a line of the TeX is not there as written.
 */
function texOffsets(source: string, tex: string): ((at: number) => number) | null {
  const lines: { tex: number; source: number }[] = [];
  let inTex = 0;
  let inSource = 0;
  for (const line of tex.split("\n")) {
    const written = line.replace(/\r$/, "");
    const found = source.indexOf(written, inSource);
    if (found < 0) return null;
    lines.push({ tex: inTex, source: found });
    inTex += line.length + 1;
    inSource = found + written.length;
  }
  return (at) => {
    const line = lines.filter((candidate) => candidate.tex <= at).at(-1)!;
    return line.source + at - line.tex;
  };
}
