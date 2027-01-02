/**
 * Picking a part of an inline formula with the mouse (spec R-INL-2), as a hand
 * does it: a press and a release beside a symbol's edge, in the thin strip
 * above or below the formula, on a radical or a fraction bar, a drag of a
 * pixel or two, and Shift. The ask: what the drag covered is what is selected,
 * and nothing beside it; a click stays the click it was.
 */
import { act, cleanup, fireEvent, render, waitFor } from "@testing-library/react";
import type { Editor } from "@tiptap/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { LatticeVisualMarkdownEditor } from "../lattice-visual-editor";

vi.mock("@tauri-apps/plugin-clipboard-manager", () => ({ writeText: vi.fn(async () => {}) }));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: vi.fn(async () => undefined) }));

const SYMBOL = 10;
const computedStyle = window.getComputedStyle.bind(window);

beforeEach(() => {
  // jsdom cannot compute the style of KaTeX's MathML, and lays nothing out: each symbol stands in a column of its own.
  vi.spyOn(window, "getComputedStyle").mockImplementation((element, pseudo) => computedStyle(element.namespaceURI === "http://www.w3.org/1998/Math/MathML" ? element.closest("span")! : element, pseudo));
  Range.prototype.getClientRects ??= () => [] as unknown as DOMRectList;
  vi.spyOn(Range.prototype, "getClientRects").mockImplementation(function (this: Range) {
    const drawing = this.startContainer.parentElement?.closest(".katex-html");
    if (!drawing) return [] as unknown as DOMRectList;
    const before = document.createRange();
    before.setStart(drawing, 0);
    before.setEnd(this.startContainer, this.startOffset);
    // A prime is drawn small and high.
    const prime = this.toString() === "′";
    return [new DOMRect(before.toString().length * SYMBOL, 0, SYMBOL, prime ? SYMBOL / 2 : SYMBOL)] as unknown as DOMRectList;
  });
});
afterEach(() => { cleanup(); vi.restoreAllMocks(); Reflect.deleteProperty(document, "elementFromPoint"); });

async function open(tex = "a+b=c") {
  render(<LatticeVisualMarkdownEditor activePath="notes.md" text={`设 $${tex}$ 为真。`} onChangeMarkdown={() => true} onUndo={() => true} onRedo={() => true} />);
  await waitFor(() => expect(document.querySelector(".ProseMirror .katex")).not.toBeNull());
  const { view } = (document.querySelector(".ProseMirror") as HTMLElement & { editor: Editor }).editor;
  const drawing = view.dom.querySelector(".lx-md-math .katex-html")!;
  const paragraph = view.dom.querySelector("p")!;
  document.elementFromPoint = (_x, y) => (y >= 0 && y <= SYMBOL ? drawing : paragraph);
  vi.spyOn(view, "posAtCoords").mockReturnValue({ pos: 1, inside: 0 });
  /** The x of a symbol's left edge, `off` px away from it. */
  const left = (char: string, off = 0) => drawing.textContent!.indexOf(char) * SYMBOL + off;
  const mouse = (type: "mouseDown" | "mouseMove" | "mouseUp", x: number, y = 5, more = {}) => act(() => void fireEvent[type](document.elementFromPoint(x, y)!, { clientX: x, clientY: y, button: 0, buttons: type === "mouseUp" ? 0 : 1, ...more }));
  const drag = (from: number, to: number, y = 5) => { mouse("mouseDown", from, y); mouse("mouseMove", to); mouse("mouseUp", to); };
  const copied = () => {
    const data = new Map<string, string>();
    act(() => void fireEvent.copy(view.dom, { clipboardData: { getData: () => "", setData: (kind: string, value: string) => data.set(kind, value), clearData: () => data.clear(), types: [], files: [], items: [] } }));
    return data.get("text/plain");
  };
  /** Where jsdom would have drawn a stroke: a radical's sign, a fraction's bar. */
  const draw = (selector: string, box: DOMRect) => vi.spyOn(drawing.querySelector(selector)!, "getBoundingClientRect").mockReturnValue(box);
  return { view, drawing, left, mouse, drag, copied, draw };
}

it.each([["left to right", false], ["right to left", true]])("takes one symbol dragged from edge to edge, each end a little beside it, %s", async (_name, back) => {
  const { left, drag, copied } = await open();
  const ends = [left("b", -2), left("b", SYMBOL + 2)] as const;
  drag(ends[back ? 1 : 0], ends[back ? 0 : 1]);
  expect(copied()).toBe("$b$");
});

it("takes both ends of a drag from the middle of one symbol to the middle of another", async () => {
  const { left, drag, copied } = await open();
  drag(left("b", 5), left("c", 5));
  expect(copied()).toBe("$b=c$");
});

it.each([-3, SYMBOL + 3])("starts at the symbol when pressed in the thin strip above or below it (y %i)", async (y) => {
  const { left, drag, copied } = await open();
  drag(left("b", 5), left("=", 5), y);
  expect(copied()).toBe("$b=$");
});

it("takes the symbol a drag of two pixels crossed, and opens no field", async () => {
  const { left, drag, copied } = await open();
  drag(left("b", 4), left("b", 6));
  expect(copied()).toBe("$b$");
  expect(document.querySelector(".lx-md-formula-popover")).toBeNull();
});

it("extends a selected symbol to the one pressed with Shift", async () => {
  const { left, mouse, drag, copied } = await open();
  drag(left("b", 1), left("b", 9));
  mouse("mouseDown", left("c", 5), 5, { shiftKey: true });
  mouse("mouseUp", left("c", 5), 5, { shiftKey: true });
  expect(copied()).toBe("$b=c$");
});

it("ends where the button was let go, past the last move", async () => {
  const { left, mouse, copied } = await open();
  mouse("mouseDown", left("b", 5));
  mouse("mouseMove", left("=", 5));
  mouse("mouseUp", left("c", 5));
  expect(copied()).toBe("$b=c$");
});

it("leaves a click just above or below the formula to move the caret", async () => {
  const { view, left, mouse } = await open();
  mouse("mouseDown", left("b", 5), -3);
  mouse("mouseUp", left("b", 5), -3);
  expect(view.state.selection.toJSON().type).toBe("text");
  expect(document.querySelector(".lx-md-formula-popover")).toBeNull();
});

it("keeps a click that slips a pixel on the next line a click", async () => {
  const { view, drawing, left, mouse } = await open();
  // A line of 16px around a formula 10px tall: 3px above and below are still its own.
  view.dom.querySelector("p")!.style.lineHeight = "16px";
  vi.spyOn(drawing.closest(".lx-md-math")!, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 50, SYMBOL));
  for (const y of [-5, SYMBOL + 5]) {
    mouse("mouseDown", left("b", 5), y);
    mouse("mouseMove", left("b", 6), y);
    mouse("mouseUp", left("b", 6), y);
    expect(view.state.selection.empty, `y ${y}`).toBe(true);
  }
});

it("takes the whole root for a drag that starts on its sign", async () => {
  const { drag, copied, draw } = await open("\\sqrt{x+y}=z");
  draw(".hide-tail", new DOMRect(-20, 0, 50, SYMBOL));
  drag(-10, 25);
  expect(copied()).toBe("$\\sqrt{x+y}$");
});

it("takes the whole fraction for a drag that starts on its bar", async () => {
  const { left, drag, copied, draw } = await open("\\frac{a}{b}+c");
  draw(".frac-line", new DOMRect(0, 5, 2 * SYMBOL, 1));
  drag(left("a", 3), left("a", 7));
  expect(copied()).toBe("$\\frac{a}{b}$");
});

it.each([["the letter alone", 0, SYMBOL - 1, "$L$"], ["the letter and its prime", 0, "prime", "$L'$"]] as const)("takes %s of a primed symbol", async (_name, from, to, want) => {
  const { left, drag, copied } = await open("L'=x");
  drag(left("L", from), to === "prime" ? left("′", SYMBOL - 1) : left("L", to));
  expect(copied()).toBe(want);
});

it("takes the prime a drag runs on past its letter, below the prime", async () => {
  const { left, mouse, copied } = await open("L'=x");
  const y = SYMBOL - 1;
  mouse("mouseDown", left("L"), y);
  mouse("mouseMove", left("′", SYMBOL / 2 + 1), y);
  mouse("mouseUp", left("′", SYMBOL / 2 + 1), y);
  expect(copied()).toBe("$L'$");
});
