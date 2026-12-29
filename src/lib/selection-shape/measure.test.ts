/**
 * textLineBoxes (measure.ts) remembers what it measured, because measuring every
 * selected line on every frame of a drag made selecting a long passage lag
 * (reported on 0.41.0). Remembered or not, a line's box runs from its first
 * glyph to its last, wherever the lines now stand.
 */
import fc from "fast-check";
import { afterEach, expect, it } from "vitest";
import { textLineBoxes } from "./measure";

/** Every character is 8 wide, so an edit or a shifted selection can leave the page's line rects as they were. */
const WIDE = 8;

interface Page { data: string; cuts: number[]; from: number; to: number; x: number; y: number }

const had = Object.getOwnPropertyDescriptor(Range.prototype, "getClientRects");
afterEach(() => {
  if (had) Object.defineProperty(Range.prototype, "getClientRects", had);
  else delete (Range.prototype as Partial<Range>).getClientRects;
});

/** The lines `[start, end)` the text wraps into at `cuts`. */
function linesOf({ data, cuts }: Page): [number, number][] {
  const ends = [...new Set(cuts.map((cut) => cut % data.length).filter((cut) => cut > 0))].sort((a, b) => a - b);
  return [0, ...ends].map((start, line) => [start, ends[line] ?? data.length]);
}

const box = (page: Page, line: number, start: number, from: number, to: number) => ({
  left: page.x + WIDE * (from - start), right: page.x + WIDE * (to - start), top: page.y + 30 * line, bottom: page.y + 30 * line + 20,
});

/** What the page says the selection covers, and from that the ink: blanks at a line's ends left out, an all-blank line kept. */
function expected(page: Page) {
  return linesOf(page).flatMap(([start, end], line) => {
    const from = Math.max(start, page.from);
    const to = Math.min(end, page.to);
    if (from >= to) return [];
    const part = page.data.slice(from, to);
    const first = from + part.length - part.trimStart().length;
    return [part.trim() ? box(page, line, start, first, first + part.trim().length) : box(page, line, start, from, to)];
  });
}

const text = fc.array(fc.constantFrom("a", "b", " "), { minLength: 1, maxLength: 24 }).map((chars) => chars.join(""));
const cuts = fc.array(fc.nat(23), { maxLength: 3 });
const change = fc.oneof(
  fc.record({ kind: fc.constant("move" as const), x: fc.integer({ min: -400, max: 400 }), y: fc.integer({ min: -400, max: 400 }) }),
  fc.record({ kind: fc.constant("select" as const), a: fc.nat(), b: fc.nat() }),
  fc.record({ kind: fc.constant("shift" as const), by: fc.constantFrom(-1, 1) }),
  fc.record({ kind: fc.constant("edit" as const), data: text }),
  fc.record({ kind: fc.constant("retype" as const), at: fc.nat(), char: fc.constantFrom("a", "b", " ") }),
  fc.record({ kind: fc.constant("wrap" as const), cuts }),
);

function changed(page: Page, step: typeof change extends fc.Arbitrary<infer T> ? T : never): Page {
  if (step.kind === "move") return { ...page, x: step.x, y: step.y };
  if (step.kind === "wrap") return { ...page, cuts: step.cuts };
  if (step.kind === "shift") {
    const by = page.from + step.by >= 0 && page.to + step.by <= page.data.length ? step.by : 0;
    return { ...page, from: page.from + by, to: page.to + by };
  }
  if (step.kind === "select") {
    const [from, last] = [step.a % page.data.length, step.b % page.data.length].sort((a, b) => a - b) as [number, number];
    return { ...page, from, to: last + 1 };
  }
  if (step.kind === "retype") {
    const at = step.at % page.data.length;
    return { ...page, data: page.data.slice(0, at) + step.char + page.data.slice(at + 1) };
  }
  return { ...page, data: step.data, from: 0, to: step.data.length };
}

it("gives the same ink boxes for a remembered line as the page holds now, through moves, edits, reselections and rewraps", () => {
  let page: Page;
  const node = document.createTextNode("");
  Range.prototype.getClientRects = function (this: Range) {
    const rects = linesOf(page).flatMap(([start, end], line) => {
      const from = Math.max(start, this.startOffset);
      const to = Math.min(end, this.endOffset);
      if (from >= to) return [];
      const { left, right, top, bottom } = box(page, line, start, from, to);
      return [new DOMRect(left, top, right - left, bottom - top)];
    });
    return rects as unknown as DOMRectList;
  };
  fc.assert(
    fc.property(text, cuts, fc.array(change, { minLength: 1, maxLength: 12 }), (data, wraps, steps) => {
      page = { data, cuts: wraps, from: 0, to: data.length, x: 0, y: 0 };
      for (const step of [null, ...steps]) {
        if (step) page = changed(page, step);
        // One text node throughout, as on the page: what it remembers carries from step to step.
        node.data = page.data;
        expect(textLineBoxes(node, page.from, page.to, 16, false)).toEqual(expected(page));
      }
    }),
    { seed: 1057, numRuns: 1000 },
  );
});
