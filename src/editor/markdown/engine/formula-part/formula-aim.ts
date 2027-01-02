/**
 * Which symbols of a drawn formula a pointer means (spec R-INL-2). A hand
 * aims either at the edges of what it wants or at the middles of its two end
 * symbols, and misses either by a pixel or two, so the nearest symbol to each
 * end alone takes the neighbour about half the time.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import type { Ink, Reading } from "./formula-glyphs";
import type { End } from "./tex-piece";

export type Spot = { x: number; y: number };

type Box = { end: End; left: number; right: number; top: number; bottom: number; middle: number };

function boxes(reading: Reading): Box[] {
  const all: Box[] = [];
  for (const { char, end, rects } of reading.ink) {
    if (!char || !end) continue;
    // A prime alone on its letter reaches down to the letter's foot: a hand drags on past the letter, not up.
    const letter = char === "′" && end.item.scripts?.every((script) => !script.row) ? all.filter((box) => box.end.item === end.item && box.end.onBase).at(-1) : undefined;
    for (const { left, right, top, bottom } of rects()) all.push({ end, left, right, top, bottom: Math.max(bottom, letter?.bottom ?? bottom), middle: (left + right) / 2 });
  }
  return all;
}

function nearest(all: readonly Box[], { x, y }: Spot): Box | null {
  let best: Box | null = null;
  let distance = Infinity;
  for (const box of all) {
    const dx = Math.max(box.left - x, 0, x - box.right);
    // Rows are told apart before columns: a numerator from its denominator.
    const dy = Math.max(box.top - y, 0, y - box.bottom);
    const from = dx * dx + 4 * dy * dy + Math.hypot(x - box.middle, y - (box.top + box.bottom) / 2) / 1000;
    if (from < distance) [best, distance] = [box, from];
  }
  return best;
}

/** On one row: either's middle height is within the other. A subscript is on its base's row, not its superscript's. */
function level(a: Box, b: Box): boolean {
  const within = (one: Box, other: Box) => (one.top + one.bottom) / 2 >= other.top && (one.top + one.bottom) / 2 <= other.bottom;
  return within(a, b) || within(b, a);
}

/** The symbol nearest a point: the end a click means. */
export const nearestEnd = (reading: Reading, spot: Spot): End | null => nearest(boxes(reading), spot)?.end ?? null;

/** Whether a drag from `spot` to `x` has passed the middle of a symbol on its row. */
export function crossed(reading: Reading, spot: Spot, x: number): boolean {
  const all = boxes(reading);
  const at = nearest(all, spot);
  return Boolean(at && all.some((box) => level(box, at) && box.middle >= Math.min(spot.x, x) && box.middle <= Math.max(spot.x, x)));
}

/** How much of one symbol a drag covers to mean that symbol alone. */
const COVERED = 0.75;

/**
 * The ends of a drag from `a` to `b` within one formula, in that order, or
 * null where they are on different rows and each end stands for itself.
 * A drag over most of one symbol, neither end past the middle of the next,
 * takes that symbol. Otherwise the two symbols are those either aim misses
 * by least: their outer edges, or their middles.
 */
export function endsBetween(reading: Reading, a: Spot, b: Spot): [End, End] | null {
  const all = boxes(reading);
  const back = a.x > b.x;
  const [l, r] = back ? [b, a] : [a, b];
  const leftmost = nearest(all, l);
  const rightmost = nearest(all, r);
  if (!leftmost || !rightmost || !level(leftmost, rightmost)) return null;
  const first = nearest(all.filter((box) => box.middle >= l.x), l);
  const last = nearest(all.filter((box) => box.middle <= r.x), r);
  if (first && first.left === last?.left && first.top === last.top && Math.min(r.x, first.right) - Math.max(l.x, first.left) >= COVERED * (first.right - first.left)) {
    return [first.end, first.end];
  }
  let best: [End, End] = [leftmost.end, rightmost.end];
  let miss = Infinity;
  const ending = all.filter((box) => level(box, rightmost));
  for (const i of all.filter((box) => level(box, leftmost))) {
    for (const j of ending) {
      // Side by side: one above the other is no run from left to right.
      if (i !== j && j.left < i.middle) continue;
      let by = (l.x - i.left) ** 2 + (r.x - j.right) ** 2;
      if (i !== j) by = Math.min(by, (l.x - i.middle) ** 2 + (r.x - j.middle) ** 2);
      if (by < miss) [best, miss] = [[i.end, j.end], by];
    }
  }
  return back ? [best[1], best[0]] : best;
}

/** How far into a symbol a drag from outside the formula runs before it has it, as a share of its width. */
const INTO = 0.2;

/** The end of a drag whose other end is outside the formula: `first` where the selection runs on rightwards from it. */
export function endInto(reading: Reading, spot: Spot, first: boolean): End | null {
  const all = boxes(reading);
  const at = nearest(all, spot);
  const reached = at && nearest(all.filter((box) => level(box, at) && (first ? box.right - INTO * (box.right - box.left) >= spot.x : box.left + INTO * (box.right - box.left) <= spot.x)), spot);
  return (reached ?? at)?.end ?? null;
}

/** How far from a fraction's bar a press is still on it, and from a radical's symbols a press on its sign is, in px. */
const BAR_PX = 1.5;
const SIGN_PX = 2;

/** Whether a symbol stands under the radical `ink` draws. */
function under(ink: Ink, radical: End): boolean {
  const radicand = radical.item.rows.at(-1);
  for (let item = ink.end?.item ?? null; item; item = item.row.owner) if (item.row === radicand) return true;
  return false;
}

/** The fraction or root whose bar or sign is pressed, which no symbol stands for. */
export function strokeAt(reading: Reading, { x, y }: Spot): End | null {
  for (const ink of reading.ink) {
    if (!ink.stroke || !ink.end) continue;
    const [box] = ink.rects();
    if (!box || x < box.left || x > box.right) continue;
    if (ink.stroke === "bar") {
      if (Math.abs(y - (box.top + box.bottom) / 2) <= BAR_PX) return ink.end;
    } else if (y >= box.top && y <= box.bottom) {
      const radicand = boxes({ ...reading, ink: reading.ink.filter((other) => under(other, ink.end!)) });
      if (radicand.length && x < Math.min(...radicand.map((symbol) => symbol.left)) - SIGN_PX) return ink.end;
    }
  }
  return null;
}
