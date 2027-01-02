// @vitest-environment jsdom
import { EditorState, StateField } from "@codemirror/state";
import { Decoration, EditorView, WidgetType } from "@codemirror/view";
import { afterAll, beforeAll, describe, expect, it, vi } from "vitest";
import { selectionShape } from "./selection-layer";

const box = (left: number, top: number, right: number, bottom: number) =>
  ({ left, top, right, bottom, x: left, y: top, width: right - left, height: bottom - top }) as DOMRect;

/** A drawn formula with a box of its own, since jsdom lays nothing out. */
class Formula extends WidgetType {
  constructor(readonly block: boolean) {
    super();
  }
  toDOM() {
    const dom = document.createElement(this.block ? "div" : "span");
    // The editor sets the property on a widget; jsdom, unlike a browser, does not reflect it to the attribute.
    dom.setAttribute("contenteditable", "false");
    dom.getBoundingClientRect = () => box(300, 100, 340, 130);
    return dom;
  }
}

beforeAll(() => {
  Range.prototype.getClientRects = () => [] as unknown as DOMRectList;
  Range.prototype.getBoundingClientRect = () => box(0, 0, 0, 0);
});
afterAll(() => {
  Reflect.deleteProperty(Range.prototype, "getClientRects");
  Reflect.deleteProperty(Range.prototype, "getBoundingClientRect");
});

// The ask: a selected formula looks selected. CodeMirror leaves replacements of
// 20 characters or more out of `visibleRanges`, which the shape is drawn from.
describe("the selection's shape over a drawn formula", () => {
  it.each([
    ["a display formula", "above\n\\[ E = mc^2 + \\int_0^1 f(x) \\]\nbelow", true],
    ["a long inline formula", "with $\\sum_{i=1}^{n} \\alpha_i x_i + \\beta$ here", false],
  ])("covers %s", async (_, doc, block) => {
    const from = doc.indexOf(block ? "\\[" : "$");
    const to = doc.lastIndexOf(block ? "\\]" : "$") + (block ? 2 : 1);
    const replaced = Decoration.set(Decoration.replace({ widget: new Formula(block), block }).range(from, to));
    const formulas = StateField.define({
      create: () => replaced,
      update: (value) => value,
      provide: (field) => EditorView.decorations.from(field),
    });
    const view = new EditorView({
      parent: document.body,
      state: EditorState.create({ doc, selection: { anchor: 0, head: doc.length }, extensions: [formulas, selectionShape] }),
    });
    // The shape reaches as far as the formula's box, the only thing here with a size.
    await vi.waitFor(() => expect(view.dom.querySelector(".cm-lx-selection-shape path")?.getAttribute("d")).toMatch(/\b3[34]\d(\.5)?\b/));
    view.destroy();
  });
});
