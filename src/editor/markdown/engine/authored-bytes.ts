/**
 * An edit to a block that has to be written again, made in the bytes the file
 * holds. The serializer spells a list as a whole, so one typed letter would
 * otherwise pad its tables, markers, fences and blank lines its own way. What
 * differs between its spelling of the block as opened and as edited is the
 * edit; only that goes into the file's bytes. The caller reads the result back:
 * where the two spellings part from the file, the edit may not fit.
 */
import type { Node as PmNode } from "@tiptap/pm/model";
import { preciseOps } from "../../../overleaf/ot";

/** `[from, to)` of one text replaced by `insert`. */
type Change = { from: number; to: number; insert: string };

function changes(before: string, after: string): Change[] {
  const result: Change[] = [];
  // Each op is placed in the text the ops before it left.
  let shift = 0;
  for (const { p, d, i = "" } of preciseOps(before, after)) {
    const from = p - shift;
    const last = result.at(-1);
    // A replacement arrives as a deletion, then an insertion where it ended.
    if (last?.to === from) {
      last.insert += i;
      last.to += d?.length ?? 0;
    } else {
      result.push({ from, to: from + (d?.length ?? 0), insert: i });
    }
    shift += i.length - (d?.length ?? 0);
  }
  return result;
}

/**
 * `source` with what turned `before` into `after`. Where the file has white
 * space the serializer would not write and the edit lands beside it, the edit
 * goes after it; `overPadding` puts the edit in its place, as typing into a
 * fence that holds one blank line needs.
 */
export function carryEdit(source: string, before: string, after: string, overPadding: boolean): string {
  const authored = changes(before, source);
  /** Where an offset of `before` stands in `source`; `end` closes a replaced range, so it takes no bytes added there. */
  const place = (offset: number, end: boolean) => {
    let shift = 0;
    for (const { from, to, insert } of authored) {
      if (from > offset || (end && from === offset)) break;
      if (to > offset) return from + shift + (end ? insert.length : 0);
      shift += insert.length - (to - from);
    }
    return offset + shift;
  };
  const splices: Change[] = [];
  for (const { from, to, insert } of changes(before, after)) {
    const start = place(from, false);
    splices.push({ from: start, to: to === from ? start : Math.max(start, place(to, true)), insert });
    if (to !== from) continue;
    for (const padding of authored) {
      if (padding.from !== padding.to || !/^\s+$/.test(padding.insert)) continue;
      if (before.slice(Math.min(from, padding.from), Math.max(from, padding.from)).trim()) continue;
      // A space typed where the file already ends its line with one, as after an empty item's marker, is that space.
      const typedSpace = padding.from === from && /^[ \t]/.test(insert) && /^[ \t]+$/.test(padding.insert)
        && (before[from] ?? "\n") === "\n";
      if (!overPadding && !typedSpace) continue;
      const at = place(padding.from, true);
      splices.push({ from: at, to: at + padding.insert.length, insert: "" });
    }
  }
  // From the end, so the offsets before stay; of two at one offset, the removal goes first.
  return splices.sort((a, b) => b.from - a.from || b.to - a.to)
    .reduce((result, { from, to, insert }) => result.slice(0, from) + insert + result.slice(to), source);
}

/** Whether a list is, or is inside, `node`. A component's body and a row of columns keep their bytes block by block. */
export function holdsList(node: PmNode): boolean {
  if (node.type.name === "latticeComponent" || node.type.name === "latticeColumns") return false;
  return node.type.name.endsWith("List") || node.children.some(holdsList);
}
