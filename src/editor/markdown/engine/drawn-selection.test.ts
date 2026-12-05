/**
 * The drawn selection (drawn-selection.ts): one band per line, as tall as the
 * line's glyphs on every line of a block and only as wide as its selected
 * text, where WebKit's highlight stretched a lower line up through the
 * leading and filled past a line's end (LEO-272).
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { describe, expect, it } from "vitest";
import { selectionBands, type Box, type SelectedRun } from "./drawn-selection";

const paragraph = document.createElement("p");
const heading = document.createElement("h2");
const metrics = (block: Element) => (block === heading ? { fontSize: 22, lineHeight: 29 } : { fontSize: 17, lineHeight: 28 });
const run = (block: Element, left: number, right: number, top: number, bottom: number): SelectedRun => ({ block, box: { left, right, top, bottom } });
const height = (band: Box) => band.bottom - band.top;

describe("selectionBands", () => {
  // An italic paragraph's three lines, 28px apart, glyph boxes 21px tall;
  // the selection starts mid first line and ends after "perception?" on the
  // last, as in Leo's second screenshot.
  const lines = [
    run(paragraph, 300, 640, 100, 121),
    run(paragraph, 80, 210, 128, 149), run(paragraph, 210, 236, 129, 148), run(paragraph, 236, 652, 128, 149),
    run(paragraph, 80, 440, 156, 177),
  ];

  it("gives every line of a block one band as tall as its glyphs, the first line's and the lower lines' alike", () => {
    const bands = selectionBands(lines, metrics);
    expect(bands).toHaveLength(3);
    expect(new Set(bands.map(height))).toEqual(new Set([21]));
    // No band reaches into the leading above it.
    expect(bands.map((band) => band.top)).toEqual([100, 128, 156]);
    for (let index = 1; index < bands.length; index += 1) expect(bands[index].top).toBeGreaterThanOrEqual(bands[index - 1].bottom);
  });

  it("ends each band at its line's last selected glyph, never at the block's edge", () => {
    const bands = selectionBands(lines, metrics);
    expect(bands.map((band) => [band.left, band.right])).toEqual([[300, 640], [80, 652], [80, 440]]);
  });

  it("keeps a taller fallback-font run (CJK in italic Latin) inside the block's line", () => {
    const [band] = selectionBands([run(paragraph, 80, 200, 100, 121), run(paragraph, 200, 260, 96, 128)], metrics);
    expect(height(band)).toBeLessThanOrEqual(28);
    expect(band.left).toBe(80);
    expect(band.right).toBe(260);
  });

  it("bands each block apart, a heading at its own size, and paints nothing for an empty run at a wrap", () => {
    const bands = selectionBands([
      run(heading, 80, 400, 40, 66),
      run(paragraph, 400, 400, 100, 121),
      run(paragraph, 80, 300, 100, 121),
    ], metrics);
    expect(bands.map(({ block, ...box }) => [block, box])).toEqual([[heading, { left: 80, right: 400, top: 40, bottom: 66 }], [paragraph, { left: 80, right: 300, top: 100, bottom: 121 }]]);
  });

  it("draws a block atom (a display formula) as its own box, taller than any line", () => {
    const formula = document.createElement("div");
    const [band] = selectionBands([run(formula, 80, 500, 100, 180)], (block) => (block === formula ? null : metrics(block)));
    expect(height(band)).toBe(80);
  });

  it("does not merge two blocks' lines that sit side by side (table cells)", () => {
    const cell = document.createElement("td");
    const other = document.createElement("td");
    const bands = selectionBands([run(cell, 80, 120, 100, 121), run(other, 200, 260, 100, 121)], metrics);
    expect(bands.map((band) => [band.left, band.right])).toEqual([[80, 120], [200, 260]]);
  });
});
