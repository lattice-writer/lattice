/**
 * The boxes around selected blocks (drawn-selection.ts). The shape a text
 * selection is painted as has its own tests in lib/selection-shape.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { afterEach, describe, expect, it, vi } from "vitest";
import { selectedBlockBox, separatedBoxes, type Box } from "./drawn-selection";

afterEach(() => {
  vi.restoreAllMocks();
});

/** An element whose border box is `box`, as a browser's layout would report it. */
function withBox(tag: string, box: Box): HTMLElement {
  const element = document.createElement(tag);
  element.getBoundingClientRect = () =>
    ({ left: box.left, right: box.right, top: box.top, bottom: box.bottom, width: box.right - box.left, height: box.bottom - box.top, x: box.left, y: box.top, toJSON: () => ({}) }) as DOMRect;
  return element;
}

describe("selectedBlockBox", () => {
  it("outsets a selected block's border box by 4px on every side", () => {
    const paragraph = withBox("p", { left: 100, right: 400, top: 50, bottom: 80 });
    expect(selectedBlockBox(paragraph)).toEqual({ left: 96, right: 404, top: 46, bottom: 84 });
  });

  it("widens a selected list item left over its list's bullet padding before outsetting it", () => {
    const list = withBox("ul", { left: 120, right: 400, top: 0, bottom: 100 });
    vi.spyOn(window, "getComputedStyle").mockImplementation(
      (element) => ({ direction: "ltr", paddingLeft: element === list ? "24px" : "0px", paddingRight: "0px" }) as CSSStyleDeclaration,
    );
    const item = withBox("li", { left: 120, right: 400, top: 50, bottom: 80 });
    list.appendChild(item);
    // The bullet sits in the list's own left padding, so the box reaches 24px further left than the item's border box, then outsets 4px more.
    expect(selectedBlockBox(item)).toEqual({ left: 92, right: 404, top: 46, bottom: 84 });
  });

  it("widens a right-to-left list item right over its bullet padding instead of left", () => {
    const list = withBox("ul", { left: 120, right: 400, top: 0, bottom: 100 });
    vi.spyOn(window, "getComputedStyle").mockImplementation(
      (element) => ({ direction: "rtl", paddingLeft: "0px", paddingRight: element === list ? "24px" : "0px" }) as CSSStyleDeclaration,
    );
    const item = withBox("li", { left: 120, right: 400, top: 50, bottom: 80 });
    list.appendChild(item);
    expect(selectedBlockBox(item)).toEqual({ left: 116, right: 428, top: 46, bottom: 84 });
  });
});

describe("separatedBoxes", () => {
  it("leaves blocks already more than BLOCK_GAP apart untouched", () => {
    const boxes: Box[] = [{ left: 0, right: 400, top: 0, bottom: 100 }, { left: 0, right: 400, top: 104, bottom: 200 }];
    expect(separatedBoxes(boxes)).toEqual(boxes);
  });

  it("cuts two overlapping outset boxes back to meet 2px apart at the middle of the gap between them", () => {
    // Two list items 4px apart (their text's own gap), each outset 4px: the boxes overlap by 4px.
    const above = { left: 0, right: 400, top: 0, bottom: 84 };
    const below = { left: 0, right: 400, top: 80, bottom: 180 };
    const [separatedAbove, separatedBelow] = separatedBoxes([above, below]);
    expect(separatedAbove!.bottom).toBeCloseTo(81, 5);
    expect(separatedBelow!.top).toBeCloseTo(83, 5);
    expect(separatedBelow!.top - separatedAbove!.bottom).toBeCloseTo(2, 5);
    // Neither box's other edges, nor either's horizontal extent, moved.
    expect(separatedAbove).toMatchObject({ left: 0, right: 400, top: 0 });
    expect(separatedBelow).toMatchObject({ left: 0, right: 400, bottom: 180 });
  });

  it("leaves side-by-side boxes (a table's selected cells) untouched even where they overlap vertically", () => {
    const left = { left: 0, right: 100, top: 0, bottom: 50 };
    const right = { left: 100, right: 200, top: 0, bottom: 50 };
    expect(separatedBoxes([left, right])).toEqual([left, right]);
  });
});
