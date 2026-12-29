// @vitest-environment jsdom
import katex from "katex";
import { beforeAll, beforeEach, describe, expect, it } from "vitest";

/** A box as a browser hands it out: its sides live on the prototype, where an object spread misses them. */
class Box {
  get left() { return 1; }
  get right() { return 2; }
  get top() { return 3; }
  get bottom() { return 4; }
}

const math = (tex: string, displayMode = false) => katex.renderToString(tex, { displayMode, output: "htmlAndMathml" });

/** The text a copy puts on the clipboard, or null when the engine's own copy is left to run. */
function copy() {
  let text: string | null = null;
  const event = new Event("copy", { bubbles: true, cancelable: true });
  Object.defineProperty(event, "clipboardData", { value: { setData: (_: string, value: string) => { text = value; } } });
  document.body.dispatchEvent(event);
  expect(event.defaultPrevented).toBe(text !== null);
  return text as string | null;
}

const select = (from: Node, fromOffset: number, to: Node, toOffset: number) =>
  document.getSelection()!.setBaseAndExtent(from, fromOffset, to, toOffset);
const all = (element: Element) => document.getSelection()!.selectAllChildren(element);
const get = (selector: string) => document.querySelector(selector)!;

describe("the Agent page's frame script", () => {
  beforeAll(async () => {
    Element.prototype.getBoundingClientRect = () => new Box() as DOMRect;
    await import("./synara-frame.js");
    document.documentElement.dataset.synaraEmbed = "true";
  });
  beforeEach(() => {
    document.body.innerHTML = `<p id="a">Energy ${math("E = mc^2")} at rest.</p>${math("\\int_0^1 x\\,dx", true)}<p id="b">No math here.</p>`;
    document.getSelection()!.removeAllRanges();
  });

  it("copies inline and display formulas as delimited TeX", () => {
    all(document.body);
    expect(copy()).toBe("Energy $E = mc^2$ at rest.$$\n\\int_0^1 x\\,dx\n$$No math here.");
  });

  it("takes the whole formula when the selection starts or ends inside it", () => {
    const glyph = document.createTreeWalker(get("#a .katex-html"), NodeFilter.SHOW_TEXT).nextNode()!;
    select(glyph, 0, glyph, 1);
    expect(copy()).toBe("$E = mc^2$");
    select(get("#a").firstChild!, 0, glyph, 1);
    expect(copy()).toBe("Energy $E = mc^2$");
    select(glyph, 0, get("#a").lastChild!, 8);
    expect(copy()).toBe("$E = mc^2$ at rest");
  });

  it("leaves the page and the selection as they were", () => {
    const html = document.body.innerHTML;
    const formula = get("#a .katex");
    const range = () => document.getSelection()!.toString();
    all(get("#a"));
    const selected = range();
    copy();
    expect(document.body.innerHTML).toBe(html);
    expect(get("#a .katex")).toBe(formula);
    expect(range()).toBe(selected);
  });

  it("leaves a copy without formulas to the engine", () => {
    all(get("#b"));
    expect(copy()).toBeNull();
    // Up to the formula's edge, taking none of it.
    select(get("#a").firstChild!, 0, get("#a"), 1);
    expect(copy()).toBeNull();
  });

  it("hands out a formula's box as properties an object spread keeps", () => {
    const box = { ...get("#a .katex").getBoundingClientRect() };
    expect(box).toMatchObject({ left: 1, right: 2, top: 3, bottom: 4 });
  });

  it("does nothing in a document Synara has not marked as embedded", () => {
    delete document.documentElement.dataset.synaraEmbed;
    all(document.body);
    expect(copy()).toBeNull();
    document.documentElement.dataset.synaraEmbed = "true";
  });
});
