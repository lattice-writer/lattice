/**
 * In an exported PDF a heading moves to the next page together with a tall
 * picture given as `<img width="100%">`, rather than staying alone at the
 * foot of the page before. The boxes are WebKit's, read from the print of an
 * 826 × 1077 figure under a heading.
 */
import { afterEach, expect, it } from "vitest";
import { fitCells, fitFormulas, fitPages, keepWithNext } from "./print-keep";

afterEach(() => document.body.replaceChildren());

/** jsdom lays nothing out, so each element is handed its box. */
function place(element: Element, top: number, width: number, height: number) {
  element.getBoundingClientRect = () => new DOMRect(0, top, width, height);
}

it("narrows a picture after a heading to the print's height cap and keeps the two together", () => {
  document.body.innerHTML = '<div style="--lx-md-image-max-height: 720px; line-height: 23.8px">'
    + '<h2>Multi-head attention</h2><p class="lx-md-figure"><span class="lx-md-image"></span></p></div>';
  const surface = document.body.firstElementChild as HTMLElement;
  place(surface.querySelector("h2")!, 358, 640, 25);
  place(surface.querySelector(".lx-md-figure")!, 393, 640, 834);
  place(surface.querySelector(".lx-md-image")!, 393, 640, 834);

  // 720 px high at 826:1077 is 552 px wide; the heading keeps its 10 px gap and those 720 px.
  expect(keepWithNext(surface).split("\n")).toEqual([
    ".lx-md-editor.lx-md-print .lx-md-surface > :nth-child(1) { --lx-md-keep: 730px; }",
    ".lx-md-editor.lx-md-print .lx-md-surface > :nth-child(2) .lx-md-image { max-width: 552px; }",
  ]);
});

/**
 * With no heading before it, a sized picture taller than a page is narrowed to
 * fit one instead of being cut across two, and one that fits keeps its size.
 * The boxes are WebKit's for 600 px wide sources at `width="100%"`.
 */
it("narrows only a picture taller than a page, wherever it sits", () => {
  document.body.innerHTML = '<div class="lx-md-surface">'
    + '<p class="lx-md-figure"><span class="lx-md-image"></span></p>'
    + '<ul><li><p class="lx-md-figure"><span class="lx-md-image"></span></p></li></ul>'
    + '<p class="lx-md-figure"><span class="lx-md-image"></span></p>'
    + '<div class="lx-md-html-surface"></div>'
    + '<h2>Heading</h2><p class="lx-md-figure"><span class="lx-md-image"></span></p></div>';
  const surface = document.body.firstElementChild as HTMLElement;
  const html = surface.querySelector(".lx-md-html-surface")!.attachShadow({ mode: "open" });
  html.innerHTML = '<p align="center"><img></p>';
  const [tall, listed, fitting, headed] = surface.querySelectorAll<HTMLElement>(".lx-md-image");
  const centred = html.querySelector("img")!;
  place(tall, 0, 640, 960);
  place(listed, 0, 618, 2470);
  place(fitting, 0, 512, 768);
  place(headed, 0, 640, 960);
  place(centred, 0, 640, 960);

  fitPages(surface);

  // 830 px high at 600:900 is 553 px wide, and at 618:2470 is 207 px. The one under the heading is keepWithNext's.
  expect([tall, listed, fitting, centred, headed].map((picture) => picture.style.maxWidth))
    .toEqual(["553px", "207px", "", "553px", ""]);
});

/**
 * A heading keeps a tall picture written as `<p align="center"><img width>`
 * too, which an HTML block draws in its shadow root.
 */
it("keeps a heading with the tall centred picture of the HTML block after it", () => {
  document.body.innerHTML = '<div style="--lx-md-image-max-height: 720px; line-height: 23.8px">'
    + '<h2>Multi-head attention</h2><div><div class="lx-md-html-surface"></div></div></div>';
  const surface = document.body.firstElementChild as HTMLElement;
  const html = surface.querySelector(".lx-md-html-surface")!.attachShadow({ mode: "open" });
  html.innerHTML = '<p align="center"><img></p>';
  const picture = html.querySelector("img")!;
  place(surface.querySelector("h2")!, 358, 640, 25);
  place(surface.querySelector("h2 + div")!, 393, 640, 1117);
  place(picture, 409, 640, 1085);

  // 720 px high at 640:1085 is 424 px wide; the heading keeps its 10 px gap, the block's 16 px and those 720 px.
  expect(keepWithNext(surface)).toBe(".lx-md-editor.lx-md-print .lx-md-surface > :nth-child(1) { --lx-md-keep: 746px; }");
  expect(picture.style.maxWidth).toBe("424px");
});

/**
 * A display formula wider than the page is shown whole in an exported PDF, not
 * cut off at its right edge; one that fits, and every number, is left alone.
 * The boxes are WebKit's for a loss function in a 608 px column, whose text
 * narrows a little less than its font size does: 752 thousandths, the ratio
 * of the widths, still leaves it 3 px over.
 */
it("shrinks only a formula wider than its column, until it is inside it", () => {
  const formula = (parts: number) => '<span class="katex-display"><span class="katex"><span class="katex-html">'
    + '<span class="katex-base"></span>'.repeat(parts) + '<span class="katex-tag"></span></span></span></span>';
  document.body.innerHTML = `<div>${formula(1)}${formula(2)}</div>`;
  const surface = document.body.firstElementChild as HTMLElement;
  for (const display of surface.querySelectorAll(".katex-display")) {
    Object.defineProperty(display, "clientWidth", { value: 608 });
  }
  const [fitting, first, last] = surface.querySelectorAll<HTMLElement>(".katex-base");
  fitting.getBoundingClientRect = () => new DOMRect(237, 0, 166, 40);
  // Its first and last parts, as measured at each size.
  const drawn = (part: HTMLElement, boxes: Record<string, [left: number, width: number]>) => {
    part.getBoundingClientRect = () => new DOMRect(boxes[part.style.fontSize][0], 0, boxes[part.style.fontSize][1], 40);
  };
  drawn(first, { "": [16, 63.6], "0.752em": [16, 47.75], "0.748em": [16.33, 47.5] });
  drawn(last, { "": [736.4, 87.1], "0.752em": [561.11, 65.44], "0.748em": [558.58, 65.08] });
  for (const tag of surface.querySelectorAll(".katex-tag")) tag.getBoundingClientRect = () => new DOMRect(0, 0, 37, 20);

  fitFormulas(surface);

  expect([fitting, first, last].map((part) => part.style.fontSize)).toEqual(["", "0.748em", "0.748em"]);
  expect([...surface.querySelectorAll<HTMLElement>(".katex-tag")].map((tag) => tag.style.fontSize)).toEqual(["", ""]);
  // Only the formula that leaves its number no room is marked to stay centred above it.
  expect([...surface.querySelectorAll(".katex-html")].map((html) => html.classList.contains("lx-number-below"))).toEqual([false, true]);
});

/**
 * An exported PDF shows a running paragraph's formula whole: one that cannot
 * break and is wider than its line is shrunk to it. The widths are WebKit's for
 * an `\\underbrace` in a paragraph and a list item, and for a sum that wraps.
 */
it("shrinks only an inline formula with a part wider than its line", () => {
  const formula = (parts: number) => '<span class="lx-md-math"><span class="katex"><span class="katex-html">'
    + '<span class="katex-base"></span>'.repeat(parts) + "</span></span></span>";
  document.body.innerHTML = `<div><p>${formula(1)}</p><ul><li><p>${formula(1)}</p></li></ul><p>${formula(2)}</p></div>`;
  const surface = document.body.firstElementChild as HTMLElement;
  const paragraphs = surface.querySelectorAll("p");
  [640, 618, 640].forEach((width, index) => Object.defineProperty(paragraphs[index], "clientWidth", { value: width }));
  const parts = [...surface.querySelectorAll<HTMLElement>(".katex-base")];
  const widths = [683, 683, 600, 500].map((natural, index) => {
    const width = () => natural * (parseFloat(parts[index].style.fontSize) || 1);
    parts[index].getBoundingClientRect = () => new DOMRect(0, 0, width(), 20);
    return width;
  });

  fitFormulas(surface);

  expect(parts.map((part) => part.style.fontSize)).toEqual(["0.937em", "0.904em", "", ""]);
  expect(widths[0]()).toBeLessThanOrEqual(640);
  expect(widths[1]()).toBeLessThanOrEqual(618);
});

/**
 * A formula in a table cell that cannot break widens its column, and an
 * exported PDF cuts off what the table puts past the page. A table that is too
 * wide without its formulas keeps them as they are.
 */
it.each([
  { words: 100, shrunk: true },
  { words: 700, shrunk: false },
])("shrinks the widest formula of a table only as far as it fits ($words px of words)", ({ words, shrunk }) => {
  const formula = '<td><span class="lx-md-math"><span class="katex-html"><span class="katex-base"></span></span></span></td>';
  document.body.innerHTML = `<div><div><table><tr>${formula}${formula}</tr></table></div></div>`;
  const surface = document.body.firstElementChild as HTMLElement;
  Object.defineProperty(surface.firstElementChild, "clientWidth", { value: 640 });
  const parts = [...surface.querySelectorAll<HTMLElement>(".katex-base")];
  const widths = [700, 200].map((natural, index) => {
    const width = () => natural * (parseFloat(parts[index].style.fontSize) || 1);
    parts[index].getBoundingClientRect = () => new DOMRect(0, 0, width(), 20);
    return width;
  });
  const table = surface.querySelector("table")!;
  const tableWidth = () => words + widths[0]() + widths[1]();
  table.getBoundingClientRect = () => new DOMRect(0, 0, tableWidth(), 40);

  fitCells(surface);

  expect(parts[1].style.fontSize).toBe("");
  if (shrunk) {
    expect(tableWidth()).toBeLessThanOrEqual(641);
    expect(tableWidth()).toBeGreaterThan(636);
  } else {
    expect(parts[0].style.fontSize).toBe("");
  }
});
