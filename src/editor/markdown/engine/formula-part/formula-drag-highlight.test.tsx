/**
 * The highlight of a drag that starts in text and runs onto a formula (spec
 * R-INL-2). The browser's own range cannot enter a formula on an editable
 * page: WebKit and Blink leave it at the formula's near edge (read in both, on
 * a held drag), and put it back there on every move. What is drawn must be
 * what the editor holds. Checked for every move between two of the formula's
 * symbols, with a paint on either side of the browser putting its range back.
 */
import { act, cleanup, fireEvent, render, waitFor } from "@testing-library/react";
import type { Editor } from "@tiptap/react";
import { afterEach, expect, it, vi } from "vitest";
import { LatticeVisualMarkdownEditor } from "../lattice-visual-editor";

vi.mock("@tauri-apps/plugin-clipboard-manager", () => ({ writeText: vi.fn(async () => {}) }));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: vi.fn(async () => undefined) }));

// The formula of the report: inline, scripts only.
const TEXT = "baseline 要花 $\\text{CE} = C_{\\text{base}}/C'$ 算的。";
const SYMBOL = 10;
const computedStyle = window.getComputedStyle.bind(window);

// Each symbol of the formula as drawn, and the last one the pointer on it selects: a
// \text word is one piece, and a primed letter takes its prime, here the whole formula.
const SYMBOLS = [["CE", "CE"], ["=", "="], ["C", "C"], ["base", "base"], ["/", "/"], ["C", "′"], ["′", "′"]] as const;

afterEach(() => { cleanup(); vi.restoreAllMocks(); vi.unstubAllGlobals(); Reflect.deleteProperty(document, "elementFromPoint"); });

/** A drag from the text before the formula, held, with each symbol standing in a column of its own. */
async function dragFromText() {
  // jsdom cannot compute the style of KaTeX's MathML, and lays nothing out: each symbol stands in a column of its own.
  vi.spyOn(window, "getComputedStyle").mockImplementation((element, pseudo) => computedStyle(element.namespaceURI === "http://www.w3.org/1998/Math/MathML" ? element.closest("span")! : element, pseudo));
  Range.prototype.getClientRects ??= () => [] as unknown as DOMRectList;
  vi.spyOn(Range.prototype, "getClientRects").mockImplementation(function (this: Range) {
    const drawing = this.startContainer.parentElement?.closest(".katex-html");
    if (!drawing) return [] as unknown as DOMRectList;
    const before = document.createRange();
    before.setStart(drawing, 0);
    before.setEnd(this.startContainer, this.startOffset);
    return [new DOMRect(before.toString().length * SYMBOL, 0, SYMBOL, SYMBOL)] as unknown as DOMRectList;
  });
  render(<LatticeVisualMarkdownEditor activePath="notes.md" text={TEXT} onChangeMarkdown={() => true} onUndo={() => true} onRedo={() => true} />);
  await waitFor(() => expect(document.querySelector(".ProseMirror .katex")).not.toBeNull());
  const { editor } = document.querySelector(".ProseMirror") as HTMLElement & { editor: Editor };
  const { view } = editor;
  const text = view.dom.querySelector("p")!.firstChild as Text;
  const drawing = view.dom.querySelector(".lx-md-math .katex-html")!;
  // jsdom has no `contentEditable`, which ProseMirror sets on a formula's element; the highlight reads the attribute.
  drawing.closest(".lx-md-math")!.setAttribute("contenteditable", "false");
  vi.spyOn(view, "posAtCoords").mockReturnValue({ pos: 1 + text.data.indexOf("要花"), inside: 0 });
  // Where both engines leave their range while the pointer is inside the formula.
  const browserDrags = () => document.getSelection()!.setBaseAndExtent(text, text.data.indexOf("要花"), text, text.data.length);
  const rightEdge = () => Math.max(0, ...[...(document.querySelector(".lx-md-selection-shape path")?.getAttribute("d") ?? "").matchAll(/(-?[\d.]+)[ ,](-?[\d.]+)/g)].map((pair) => Number(pair[1])));

  act(() => view.focus());
  // Above every formula: the text before it, wherever a test says the formula is drawn.
  fireEvent.mouseDown(view.dom.querySelector("p")!, { clientX: 1, clientY: -8, button: 0, buttons: 1 });
  act(browserDrags);
  await new Promise((done) => setTimeout(done, 50));
  // Frames run by hand from here: a paint may come before `selectionchange` does.
  const frames: FrameRequestCallback[] = [];
  vi.stubGlobal("requestAnimationFrame", (frame: FrameRequestCallback) => frames.push(frame));
  let at = 0;
  const columns = SYMBOLS.map(([symbol, last]) => {
    const start = drawing.textContent!.indexOf(symbol, at);
    expect(start, symbol).toBeGreaterThanOrEqual(0);
    at = start + symbol.length;
    return { symbol, start, end: (drawing.textContent!.indexOf(last, start) + last.length) * SYMBOL };
  });
  // A formula selected whole is drawn by its element's box.
  vi.spyOn(view.nodeDOM(1 + text.data.length) as Element, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, columns.at(-1)!.end, SYMBOL));
  const paint = () => act(() => { for (const frame of frames.splice(0)) frame(0); });
  const move = (column: number, clientY = 5) => act(() => void fireEvent.mouseMove(drawing, { clientX: column * SYMBOL + 8, clientY, button: 0, buttons: 1 }));
  return { view, drawing, columns, paint, move, browserDrags, rightEdge };
}

it("shows each symbol a drag from text has reached, and never falls back to the formula's edge", async () => {
  const { columns, paint, move, browserDrags, rightEdge } = await dragFromText();
  for (const from of columns) {
    for (const to of columns) {
      for (const { symbol, start, end } of [from, to]) {
        const where = `the pointer on ${symbol} (column ${start}), moving ${from.symbol} to ${to.symbol}`;
        move(start);
        for (const before of [() => {}, browserDrags]) {
          act(before);
          paint();
          expect(rightEdge(), where).toBeGreaterThanOrEqual(end);
          expect(rightEdge(), where).toBeLessThan(end + SYMBOL);
        }
      }
    }
  }
});

it("stays on an inline formula while the pointer is in the thin strip above or below it", async () => {
  const { view, drawing, columns, paint, move, browserDrags, rightEdge } = await dragFromText();
  const paragraph = view.dom.querySelector("p")!;
  // The drawing stands from y 0 to SYMBOL; elsewhere the engine answers with the line above.
  document.elementFromPoint = (_x, y) => (y >= 0 && y <= SYMBOL ? drawing : paragraph);
  vi.mocked(view.posAtCoords).mockReturnValue({ pos: 1, inside: 0 });
  const { start, end } = columns[2]!;
  for (const y of [-4, SYMBOL + 4]) {
    move(start);
    move(start, y);
    act(browserDrags);
    paint();
    expect(rightEdge(), `y ${y}`).toBeGreaterThanOrEqual(end);
    expect(rightEdge(), `y ${y}`).toBeLessThan(end + SYMBOL);
  }
  // Well clear of it, the pointer is where the engine says.
  move(start, -8);
  expect(view.state.selection.to).toBeLessThan(1 + paragraph.textContent!.indexOf("要花") + 1);
});

// `\frac{1}{N}\sum_{i=1}^{N} x_i` as WebKit lays it out: [left, top, right, bottom] of each
// character's box, in the order KaTeX writes them. One visual line, three heights.
const STACKED = [
  ["N", 292, 79, 300, 88], ["1", 294, 66, 299, 78], ["∑", 306, 68, 321, 86], ["i", 321, 78, 325, 88], ["=", 325, 76, 333, 88],
  ["1", 333, 76, 338, 88], ["N", 321, 66, 330, 76], ["x", 341, 70, 350, 84], ["i", 350, 76, 353, 86],
] as const;

/** Whether the point is painted: even-odd over the outline's corners, which are the path's curve controls. */
function painted(path: string, x: number, y: number): boolean {
  let inside = false;
  for (const loop of path.split("M").slice(1)) {
    const corners = [...loop.matchAll(/Q(-?[\d.]+) (-?[\d.]+)/g)].map((match) => [Number(match[1]), Number(match[2])] as const);
    for (const [index, [ax, ay]] of corners.entries()) {
      const [bx, by] = corners[(index + 1) % corners.length]!;
      if (ay > y !== by > y && x < ax + ((y - ay) / (by - ay)) * (bx - ax)) inside = !inside;
    }
  }
  return inside;
}

it("covers every symbol a drag took, the lower limit of a sum included", async () => {
  vi.spyOn(window, "getComputedStyle").mockImplementation((element, pseudo) => computedStyle(element.namespaceURI === "http://www.w3.org/1998/Math/MathML" ? element.closest("span")! : element, pseudo));
  Range.prototype.getClientRects ??= () => [] as unknown as DOMRectList;
  const boxOf = ([, left, top, right, bottom]: (typeof STACKED)[number]) => new DOMRect(left, top, right - left, bottom - top);
  vi.spyOn(Range.prototype, "getClientRects").mockImplementation(function (this: Range) {
    const drawing = this.startContainer.parentElement?.closest(".katex-html");
    if (!drawing) return [] as unknown as DOMRectList;
    const before = document.createRange();
    before.setStart(drawing, 0);
    before.setEnd(this.startContainer, this.startOffset);
    const symbol = STACKED[before.toString().replace(/[\s\u200b]/g, "").length];
    return (symbol ? [boxOf(symbol)] : []) as unknown as DOMRectList;
  });
  render(<LatticeVisualMarkdownEditor activePath="notes.md" text={"取 $\\frac{1}{N}\\sum_{i=1}^{N} x_i$ 的值。"} onChangeMarkdown={() => true} onUndo={() => true} onRedo={() => true} />);
  await waitFor(() => expect(document.querySelector(".ProseMirror .katex")).not.toBeNull());
  const math = document.querySelector(".lx-md-math")!;
  const drawing = math.querySelector(".katex-html")!;
  math.setAttribute("contenteditable", "false");
  const { editor } = document.querySelector(".ProseMirror") as HTMLElement & { editor: Editor };
  // The formula's own element and its node's, which the drag and the highlight each measure.
  for (const element of new Set([math, editor.view.nodeDOM(1 + "取 ".length) as Element])) vi.spyOn(element, "getBoundingClientRect").mockReturnValue(new DOMRect(290, 67, 64, 17));
  vi.spyOn(drawing.querySelector(".frac-line")!, "getBoundingClientRect").mockReturnValue(new DOMRect(292, 77, 9, 1));
  const at = (index: number) => ({ clientX: boxOf(STACKED[index]!).x + boxOf(STACKED[index]!).width / 2, clientY: boxOf(STACKED[index]!).y + boxOf(STACKED[index]!).height / 2, button: 0, buttons: 1 });

  // From the numerator to the lower limit: the fraction and the sum with both limits.
  fireEvent.mouseDown(drawing, at(1));
  fireEvent.mouseMove(drawing, at(3));

  const shown = () => document.querySelector(".lx-md-selection-shape path")?.getAttribute("d") ?? "";
  await waitFor(() => expect(shown()).not.toBe(""));
  expect(STACKED.map((_, index) => painted(shown(), at(index).clientX, at(index).clientY))).toEqual([true, true, true, true, true, true, true, false, false]);
});
