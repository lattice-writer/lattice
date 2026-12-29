/**
 * The selection's outline (shape.ts). Asked for on LATT-923: a selection in the
 * Markdown editor looks like the PDF's, one rounded block with even room
 * around the text, joined across paragraphs; lines of a block stay one fill
 * (LATT-363), and nothing not selected is painted over.
 */
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import { selectionPath, type Rect, type SelectedBox } from "./shape";

type Point = [number, number];

/** The closed polygons of a path: each corner's two ends and the curve's middle. */
function polygons(path: string): Point[][] {
  return path.split("Z").filter(Boolean).map((contour) =>
    contour.split(/[ML]/).filter(Boolean).flatMap((corner) => {
      const [ax, ay, cx, cy, bx, by] = corner.split(/[Q ]/).map(Number) as [number, number, number, number, number, number];
      return [[ax, ay], [(ax + 2 * cx + bx) / 4, (ay + 2 * cy + by) / 4], [bx, by]] as Point[];
    }));
}

/** Whether the path, filled by the even-odd rule, holds the point. */
function painted(path: string, x: number, y: number): boolean {
  let inside = false;
  for (const points of polygons(path)) {
    points.forEach(([ax, ay], i) => {
      const [bx, by] = points[(i + 1) % points.length]!;
      if (ay > y !== by > y && x < ax + ((y - ay) / (by - ay)) * (bx - ax)) inside = !inside;
    });
  }
  return inside;
}

/** The smallest and largest painted coordinate along a line through the shape. */
function extent(path: string, at: number, axis: "x" | "y"): [number, number] {
  const hits: number[] = [];
  for (let v = 0; v <= 1200; v += 0.1) if (axis === "x" ? painted(path, v, at) : painted(path, at, v)) hits.push(v);
  return [hits[0]!, hits[hits.length - 1]!];
}

// The editor's body type: 17px on a 28px line.
const EM = 17;
const block = (name: string) => ({ name });
const paragraph = block("p");
const line = (left: number, right: number, centre: number, on: object = paragraph, em = EM, pitch = 28): SelectedBox => ({
  left, right, top: centre - 10.5, bottom: centre + 10.5, block: on, em, pitch,
});
const draw = (boxes: SelectedBox[], unselected: Rect[] = []) => selectionPath(boxes, unselected, { em: EM, lineGap: 3.5 });

describe("selectionPath", () => {
  // Three lines of an italic paragraph, the selection starting mid first line
  // and ending after "perception?" on the last (LEO-272's second screenshot).
  const lines = [line(300, 640, 110.5), line(80, 652, 138.5), line(80, 440, 166.5)];

  it("draws the lines of one block as one outline with no gap between them", () => {
    const path = draw(lines);
    expect(polygons(path)).toHaveLength(1);
    for (let y = 110.5; y <= 166.5; y += 0.5) expect(painted(path, 350, y), `at ${y}`).toBe(true);
  });

  it("leaves the set room left and right of each line's selected text", () => {
    const path = draw(lines);
    // 0.22 em of 17px on either side; the block's edge is far further off.
    const [left, right] = extent(path, 166.5, "x");
    expect(left).toBeCloseTo(80 - 3.74, 0);
    expect(right).toBeCloseTo(440 + 3.74, 0);
  });

  it("leaves the same room above a line's text as below it", () => {
    const [top, bottom] = extent(draw([line(80, 440, 100)]), 200, "y");
    // Half a glyph box (1.05 em) and 0.18 em of padding, each side of the middle.
    expect(100 - top).toBeCloseTo(0.705 * EM, 0);
    expect(bottom - 100).toBeCloseTo(0.705 * EM, 0);
  });

  it("covers the whole of a formula taller than its line and still joins the lines about it", () => {
    const formula: SelectedBox = { ...line(200, 260, 138.5), top: 118, bottom: 160, whole: true };
    const path = draw([line(80, 300, 110.5), line(80, 200, 138.5), formula, line(80, 300, 176)]);
    expect(painted(path, 230, 119)).toBe(true);
    expect(painted(path, 230, 159)).toBe(true);
    expect(polygons(path)).toHaveLength(1);
    // With no rows about it, nothing but the formula's own box reaches its edges.
    const alone = draw([line(80, 200, 138.5), formula]);
    expect(painted(alone, 230, 119)).toBe(true);
    expect(painted(alone, 230, 159)).toBe(true);
  });

  // LATT-923's answer for the gap between blocks: paint it, the room above a heading with it.
  it("joins a heading to the paragraph above it", () => {
    const heading = line(80, 220, 180, block("h3"), 20, 26);
    const path = draw([line(80, 640, 110.5), heading]);
    expect(polygons(path)).toHaveLength(1);
    expect(painted(path, 100, 145)).toBe(true);
    // The heading's own padding is in its own font size.
    expect(extent(path, 180, "x")[1]).toBeCloseTo(220 + 0.22 * 20, 0);
  });

  it("paints nothing for an empty box at a wrap", () => {
    expect(draw([line(400, 400, 110.5)])).toBe("");
  });

  // The boxes LaTeX Visual mode gave for a selection from mid-sentence over a
  // wrapped word into the next source line: the first and last rows stand over
  // one another, the short row between them over neither's left end.
  it("does not join two rows past a short selected row between them", () => {
    const next = block("cm-line");
    const row = (left: number, right: number, top: number, on: object): SelectedBox => ({ left, right, top, bottom: top + 16.9, block: on, em: 14, pitch: 23.8 });
    const path = selectionPath(
      [row(279.6, 585.6, 411.5, paragraph), row(67.6, 121.6, 435.3, paragraph), row(67.6, 375.6, 459.1, next)],
      [],
      { em: 14, lineGap: 3.5 },
    );
    // Right of the short row, between the outer two.
    expect(painted(path, 330, 443.7)).toBe(false);
    expect(painted(path, 90, 443.7)).toBe(true);
  });

  it("keeps side-by-side table cells apart", () => {
    const path = draw([line(80, 120, 110.5, block("td")), line(200, 260, 110.5, block("td"))]);
    expect(polygons(path)).toHaveLength(2);
    expect(painted(path, 160, 110.5)).toBe(false);
  });

  it("joins a row in a sideways scroller to the text below the scroller", () => {
    const clip = { left: 80, right: 300, top: 0, bottom: 118 };
    const path = draw([{ ...line(80, 300, 100), clip }, line(80, 300, 138, block("li"))]);
    expect(polygons(path)).toHaveLength(1);
  });

  it("stops at the edge of what a sideways scroller shows", () => {
    const clip = { left: 100, right: 300, top: 0, bottom: 200 };
    const path = draw([{ ...line(100, 300, 110.5), clip }]);
    expect(extent(path, 110.5, "x")).toEqual([expect.closeTo(100, 0), expect.closeTo(300, 0)]);
  });
});

/** `locked` text is never selected: a code block's header, a footnote's number. */
type Glyph = Rect & { space: boolean; line: number; block: number; locked: boolean };
type Page = { glyphs: Glyph[]; lines: { em: number; pitch: number; block: number; centre: number }[] };

/** The editor's text blocks: body prose, headings 1 and 3, a table's cell text. */
const STYLES = [
  { em: 17, leading: 1.65, above: 0 },
  { em: 30.6, leading: 1.2, above: 1.6 },
  { em: 19.9, leading: 1.3, above: 1.6 },
  { em: 14, leading: 1.5, above: 0.6 },
];

/** A glyph's width in ems: a narrow Latin letter, a wide one, a CJK character, a space. */
const WIDTHS = [0.28, 0.55, 1, 0.25];

const blockArbitrary = fc.record({
  style: fc.constantFrom(...STYLES),
  indent: fc.constantFrom(0, 25, 50),
  margin: fc.constantFrom(0, 3.4, 12, 27),
  header: fc.boolean(),
  lines: fc.array(fc.array(fc.constantFrom(0, 1, 2, 3), { minLength: 1, maxLength: 14 }), { minLength: 1, maxLength: 3 }),
});

/** Blocks laid out down a column, as the browser lays prose. */
function layOut(blocks: { style: (typeof STYLES)[number]; indent: number; margin: number; header: boolean; lines: number[][] }[]): Page {
  const page: Page = { glyphs: [], lines: [] };
  let y = 20;
  blocks.forEach(({ style: { em, leading, above }, indent, margin, header, lines }, blockIndex) => {
    const pitch = em * leading;
    y += blockIndex ? Math.max(margin, above * em) : 0;
    // A header is a short line of small text of its own block, above this one.
    const rows = header ? [[1, 1, 2, 1], ...lines] : lines;
    for (const [rowIndex, kinds] of rows.entries()) {
      const locked = header && rowIndex === 0;
      const centre = y + pitch / 2;
      let x = 40 + indent;
      for (const kind of kinds) {
        const width = WIDTHS[kind]! * em;
        page.glyphs.push({ left: x, right: x + width, top: centre - 0.525 * em, bottom: centre + 0.525 * em, space: kind === 3, line: page.lines.length, block: locked ? -1 - blockIndex : blockIndex, locked });
        x += width;
      }
      page.lines.push({ em, pitch, block: blockIndex, centre });
      y += pitch;
    }
  });
  return page;
}

/** What measure.ts hands over for glyphs `start..end`: each line's ink, and the glyph left beside each end. */
function select(page: Page, start: number, end: number) {
  const range = page.glyphs.slice(start, end).filter((glyph) => !glyph.space);
  const selected = range.filter((glyph) => !glyph.locked);
  const boxes: SelectedBox[] = page.lines.flatMap((info, index) => {
    const own = selected.filter((glyph) => glyph.line === index);
    if (!own.length) return [];
    const { em, pitch } = info;
    return [{ left: own[0]!.left, right: own[own.length - 1]!.right, top: info.centre - 0.6 * em, bottom: info.centre + 0.6 * em, block: info.block, em, pitch }];
  });
  // The nearest glyph past an end, in the block of the end's selected glyph.
  const beside = (edge: number, step: number) => {
    const own = page.glyphs[edge]?.block;
    for (let i = edge + step; page.glyphs[i]?.block === own; i += step) if (!page.glyphs[i]!.space) return [page.glyphs[i]!];
    return [];
  };
  return { boxes, unselected: end > start ? [...beside(start, -1), ...beside(end - 1, 1), ...range.filter((glyph) => glyph.locked)] : [] };
}

const pageAndRange = fc
  .tuple(fc.array(blockArbitrary, { minLength: 1, maxLength: 5 }), fc.nat(), fc.nat())
  .map(([blocks, a, b]) => {
    const page = layOut(blocks);
    const count = page.glyphs.length;
    const [start, end] = [a % (count + 1), b % (count + 1)].sort((p, q) => p - q) as [number, number];
    return { page, start, end };
  });

/** The middle of a glyph's box: its centre and the corners of its inner two fifths. */
function middles(glyph: Glyph): Point[] {
  const x = (glyph.left + glyph.right) / 2;
  const y = (glyph.top + glyph.bottom) / 2;
  const dx = (glyph.right - glyph.left) * 0.15;
  const dy = (glyph.bottom - glyph.top) * 0.15;
  return [[x, y], [x - dx, y - dy], [x + dx, y - dy], [x - dx, y + dy], [x + dx, y + dy]];
}

describe("selectionPath, over generated pages and selections", () => {
  // LATT-923: the block covers every selected character and reaches the middle of no other.
  it("covers every selected glyph and the middle of none left unselected", () => {
    fc.assert(
      fc.property(pageAndRange, ({ page, start, end }) => {
        const { boxes, unselected } = select(page, start, end);
        const path = draw(boxes, unselected);
        page.glyphs.forEach((glyph, index) => {
          if (glyph.space) return;
          const selected = index >= start && index < end && !glyph.locked;
          for (const [x, y] of middles(glyph)) {
            if (painted(path, x, y) !== selected) throw new Error(`${start}..${end} ${selected ? "leaves out" : "paints"} glyph ${index} at ${x},${y}`);
          }
        });
      }),
      { seed: 923, numRuns: 4000 },
    );
  });
});
