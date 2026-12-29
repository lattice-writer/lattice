/**
 * In an exported PDF a heading moves to the next page together with a tall
 * picture given as `<img width="100%">`, rather than staying alone at the
 * foot of the page before. The boxes are WebKit's, read from the print of an
 * 826 × 1077 figure under a heading.
 */
import { afterEach, expect, it } from "vitest";
import { fitPages, keepWithNext } from "./print-keep";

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
