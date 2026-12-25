/**
 * The ranges a transaction changed, so the engine's decoration plugins can
 * look at what an edit touched instead of the whole document: a keystroke in
 * a long file must not cost a scan of every block (spec R-SRC-13, R-PERF-10).
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import type { Node as PmNode } from "@tiptap/pm/model";
import type { Transaction } from "@tiptap/pm/state";
import { AddMarkStep, RemoveMarkStep } from "@tiptap/pm/transform";

export type Range = { from: number; to: number };

/** Changed ranges in the transaction's new document, widened to whole top-level blocks. */
export function changedBlockRanges(transaction: Transaction): Range[] {
  const { doc, mapping } = transaction;
  const ranges: Range[] = [];
  mapping.maps.forEach((map, index) => {
    const rest = mapping.slice(index + 1);
    map.forEach((_oldStart, _oldEnd, newStart, newEnd) => {
      ranges.push({ from: rest.map(newStart, -1), to: rest.map(newEnd, 1) });
    });
  });
  // Attribute-only steps map no range; the node they changed is at their position.
  transaction.steps.forEach((step, index) => {
    const position = (step as unknown as { pos?: number }).pos;
    if (typeof position === "number") {
      const mapped = mapping.slice(index + 1).map(position);
      ranges.push({ from: mapped, to: mapped + 1 });
    }
  });
  return ranges.map((range) => topLevel(doc, range.from, range.to));
}

/**
 * What a transaction changed, as whole top-level blocks: its replaced ranges,
 * and the ranges its mark steps covered (inline code toggled on or off moves
 * text in or out of a run, and a mark step maps no range).
 */
export function changedTextRanges(transaction: Transaction): Range[] {
  const { doc, mapping } = transaction;
  const ranges = changedBlockRanges(transaction);
  transaction.steps.forEach((step, index) => {
    if (!(step instanceof AddMarkStep || step instanceof RemoveMarkStep)) return;
    const rest = mapping.slice(index + 1);
    ranges.push(topLevel(doc, rest.map(step.from, -1), rest.map(step.to, 1)));
  });
  return ranges;
}

export function topLevel(doc: PmNode, from: number, to: number): Range {
  const size = doc.content.size;
  const start = doc.resolve(Math.min(from, size));
  const end = doc.resolve(Math.min(Math.max(to, from), size));
  return { from: start.depth > 0 ? start.before(1) : start.pos, to: end.depth > 0 ? end.after(1) : end.pos };
}

/** Whether any node named in `names` lies in the replaced parts of the old document. */
export function replacedAny(transaction: Transaction, names: ReadonlySet<string>): boolean {
  let found = false;
  transaction.steps.forEach((step, index) => {
    // Each step applies to the document as the steps before it left it.
    const doc = transaction.docs[index]!;
    step.getMap().forEach((oldStart, oldEnd) => {
      if (found || oldEnd <= oldStart) return;
      doc.nodesBetween(oldStart, Math.min(oldEnd, doc.content.size), (node) => {
        if (names.has(node.type.name)) found = true;
        return !found;
      });
    });
  });
  return found;
}

/** Whether any node named in `names` lies in `ranges` of `doc`. */
export function containsAny(doc: PmNode, ranges: readonly Range[], names: ReadonlySet<string>): boolean {
  let found = false;
  for (const range of ranges) {
    doc.nodesBetween(range.from, range.to, (node) => {
      if (names.has(node.type.name)) found = true;
      return !found;
    });
    if (found) break;
  }
  return found;
}
