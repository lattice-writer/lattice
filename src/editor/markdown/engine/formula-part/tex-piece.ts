/**
 * The piece of a formula between two of its symbols: what a copy of it says,
 * and what is left once it is taken out.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import type { Item, Row, Tree } from "./tex-parse";

/** Items `lo`…`hi` of `row`. */
export type Piece = {
  row: Row;
  lo: number;
  hi: number;
  /** The last item gives its base alone, without its scripts. */
  baseOnly: boolean;
  /** The piece is the whole formula. */
  whole: boolean;
  /** Where it sits in the source. */
  from: number;
  to: number;
};

/** One end of a selection: the item a symbol was written by, and whether the symbol is a scripted item's base. */
export type End = { item: Item; onBase: boolean };

/** The rows and places leading from the whole formula down to `item`. */
function path(item: Item): { row: Row; index: number }[] {
  const steps: { row: Row; index: number }[] = [];
  for (let at: Item | null = item; at; at = at.row.owner) steps.unshift({ row: at.row, index: at.index });
  return steps;
}

/**
 * The smallest well-formed piece holding both ends: a run of one row, the
 * innermost that holds both; two rows of one structure give the structure.
 */
export function pieceBetween(tree: Tree, a: End, b: End): Piece {
  const pa = path(a.item);
  const pb = path(b.item);
  let depth = 0;
  while (depth < pa.length && depth < pb.length && pa[depth]!.row === pb[depth]!.row && pa[depth]!.index === pb[depth]!.index) depth += 1;
  if (depth === pa.length || depth === pb.length || pa[depth]!.row !== pb[depth]!.row) depth -= 1;
  let row = pa[depth]!.row;
  const i = pa[depth]!.index;
  const j = pb[depth]!.index;
  let lo = Math.min(i, j);
  let hi = Math.max(i, j);
  const last = row.items[hi]!;
  // `x` of `x^2` alone: only when that end of the drag is the base symbol itself.
  const [endPath, end] = i <= j ? [pb, b] : [pa, a];
  let baseOnly = last.kind === "scripted" && !last.fused && last.base!.kind !== "empty" && endPath.length - 1 === depth && end.onBase
    && (lo !== hi || (pa.length - 1 === depth && pb.length - 1 === depth && a.onBase && b.onBase));
  // All that a group or a font holds is the group or font itself.
  while (!baseOnly && row.owner && (row.owner.kind === "group" || row.owner.kind === "wrap") && lo === 0 && hi === row.items.length - 1) {
    const owner: Item = row.owner;
    row = owner.row;
    lo = hi = owner.index;
    baseOnly = Boolean(owner.host && !owner.host.fused);
  }
  const whole = row === tree.top && lo === 0 && hi === row.items.length - 1 && !baseOnly;
  return {
    row,
    lo,
    hi,
    baseOnly,
    whole,
    from: whole ? 0 : row.items[lo]!.s,
    to: whole ? tree.tex.length : baseOnly ? row.items[hi]!.base!.e : row.items[hi]!.e,
  };
}

/** Whether what `item` itself drew is inside the piece; `onBase` for a scripted item's base symbol. */
export function holds(piece: Piece, item: Item, onBase: boolean): boolean {
  if (piece.whole) return true;
  for (let at: Item | null = item; at; at = at.row.owner) {
    if (at.row !== piece.row) continue;
    if (at.index < piece.lo || at.index > piece.hi) return false;
    if (!piece.baseOnly || at.index !== piece.hi) return true;
    // Only the base is in: its own symbol, or something inside it.
    const scripted = piece.row.items[piece.hi]!;
    if (item === scripted) return onBase;
    for (let inner: Item | null = item; inner; inner = inner.row.owner) if (inner.row.owner === scripted.base) return true;
    return false;
  }
  return false;
}

/** The piece as TeX that draws what it shows on the page: the fonts and switches around it still apply. */
export function pieceTex(tree: Tree, piece: Piece): string {
  const { tex } = tree;
  if (piece.whole) return tex.trim();
  let out = tex.slice(piece.from, piece.to);
  let row = piece.row;
  let at = piece.lo;
  for (;;) {
    const switches = row.items.slice(0, at).filter((item) => item.kind === "switch").map((item) => tex.slice(item.s, item.e)).join("");
    if (switches) out = `${switches} ${out}`;
    const owner = row.owner;
    if (!owner) break;
    if (owner.kind === "wrap" || (owner.kind === "group" && switches)) {
      out = row.braced ? tex.slice(owner.s, row.is) + out + tex.slice(row.ie, owner.e) : `${tex.slice(owner.s, row.s)}{${out}}`;
    }
    row = owner.row;
    at = owner.index;
  }
  return out;
}

/** What taking the piece out leaves: `"all"` when nothing visible remains, null when the rest would not be whole. */
export type Removal = "all" | { tex: string } | null;

const drawsNothing = (item: Item) => item.kind === "space" || item.kind === "switch";

/** `left` and `right` joined so that a command word does not swallow the letter after it. */
export function join(left: string, right: string): string {
  return /\\[a-zA-Z@]+$/.test(left) && /^[a-zA-Z@]/.test(right) ? `${left} ${right}` : left + right;
}

export function removePiece(tree: Tree, piece: Piece): Removal {
  const { tex } = tree;
  if (piece.whole) return "all";
  // The scripts left behind would move to whatever stands before them.
  if (piece.baseOnly) return null;
  const { row, lo, hi } = piece;
  const owner = row.owner;
  const emptied = row.items.every((item, index) => (index >= lo && index <= hi) || drawsNothing(item));
  if (emptied) {
    if (!owner) return "all";
    // A script, or a root's index, goes with all it held. Any other row must not be left empty.
    const script = owner.scripts?.find((other) => other.row === row);
    if (script) return rest(tex.slice(0, script.s), tex.slice(script.e));
    if (owner.command === "\\sqrt" && owner.rows.length === 2 && owner.rows[0] === row) return rest(tex.slice(0, row.s), tex.slice(row.e));
    return null;
  }
  const kept = row.items.slice(lo, hi + 1).filter((item) => item.keep).map((item) => tex.slice(item.s, item.e)).join("");
  return rest(join(tex.slice(0, row.items[lo]!.s), kept), tex.slice(row.items[hi]!.e));
}

function rest(left: string, right: string): Removal {
  const joined = join(left, right).trim();
  return joined ? { tex: joined } : "all";
}
