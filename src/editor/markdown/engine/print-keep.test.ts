/**
 * In an exported PDF a heading moves to the next page together with a tall
 * picture given as `<img width="100%">`, rather than staying alone at the
 * foot of the page before. The boxes are WebKit's, read from the print of an
 * 826 × 1077 figure under a heading.
 */
import { afterEach, expect, it } from "vitest";
import { keepWithNext } from "./print-keep";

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
  const picture = ".lx-md-editor.lx-md-print .lx-md-surface > :nth-child(2) .lx-md-image";
  expect(keepWithNext(surface).split("\n")).toEqual([
    ".lx-md-editor.lx-md-print .lx-md-surface > :nth-child(1) { --lx-md-keep: 730px; }",
    `${picture} { width: 552px !important; }`,
    `${picture}-frame { width: 100% !important; }`,
  ]);
});
