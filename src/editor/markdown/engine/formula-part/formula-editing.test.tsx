/**
 * Editing around a selected piece of a formula, in the real editor (spec
 * R-INL-2, R-CHR-2). The ask: delete and cut take only the piece, typing and
 * pasting open the formula's field with the piece replaced, Escape discards,
 * no formula is ever lost, and the passage quoted is the selected LaTeX.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import type { Editor } from "@tiptap/react";
import type { ComponentProps } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { LatticeVisualMarkdownEditor } from "../lattice-visual-editor";
import type { EditorComment } from "../../../comments/editor-comment-data";
import { readAt } from "./formula-parts";
import { isFormula, selectionBetween, type Point } from "./part-selection";
import { formulaPassageWithin } from "./selected-passage";

vi.mock("@tauri-apps/plugin-clipboard-manager", () => ({ writeText: vi.fn(async () => {}) }));
const openUrl = vi.hoisted(() => vi.fn(async (_url: string) => undefined));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl }));

const TEXT = "用 dense 拟合 $L = 1.65 + 117.8\\,C^{-0.0966}$ 算的。";
const TEX = "L = 1.65 + 117.8\\,C^{-0.0966}";

type Props = ComponentProps<typeof LatticeVisualMarkdownEditor>;
const comment = (from: number, quote: string): EditorComment => ({ id: "c1", path: "notes.md", from, to: from + quote.length, quote, prefix: "", suffix: "", body: "why", authorId: "u", authorName: "Reader", resolved: false, replies: [], createdAt: "2026-12-30T09:00:00Z", updatedAt: "2026-12-30T09:00:00Z" });
const field = () => screen.queryByRole("textbox", { name: "Formula" }) as HTMLInputElement | null;

async function open(given: Partial<ComponentProps<typeof LatticeVisualMarkdownEditor>> = {}) {
  const changes: string[] = [];
  const quoted: string[] = [];
  const view = (text: string) => <LatticeVisualMarkdownEditor activePath="notes.md" onSelectionMarkdown={(value) => quoted.push(value)}
    onChangeMarkdown={(next) => { changes.push(next); return true; }} onUndo={() => true} onRedo={() => true} {...given} text={text} />;
  const { rerender } = render(view(given.text ?? TEXT));
  await waitFor(() => expect(document.querySelector(".ProseMirror .katex")).not.toBeNull());
  const { editor } = document.querySelector(".ProseMirror") as HTMLElement & { editor: Editor };
  const surface = () => editor.view.dom;
  /** The first formula. */
  let position = -1;
  editor.state.doc.descendants((node, offset) => {
    if (position < 0 && isFormula(node)) position = offset;
  });
  const tex = () => String(editor.state.doc.nodeAt(position)?.attrs.tex);
  /** Select from the first `from` symbol to the first `to` symbol, as a drag between them does. */
  const select = (from: string, to: string, occurrence = 0) => {
    const read = readAt(editor.view, position)!;
    const end = (char: string, skip: number) => read.reading.ink.filter((ink) => ink.char === char)[skip]!.end!;
    act(() => editor.view.dispatch(editor.state.tr.setSelection(selectionBetween(editor.state.doc,
      { pos: position, inside: { ...read, end: end(from, occurrence) } }, { pos: position, inside: { ...read, end: end(to, 0) } }))));
  };
  const press = (key: string) => act(() => void fireEvent.keyDown(surface(), { key }));
  const clipboard = (type: "copy" | "cut" | "paste", text = "") => {
    const data = new Map([["text/plain", text]]);
    act(() => void fireEvent[type](surface(), {
      clipboardData: { getData: (kind: string) => data.get(kind) ?? "", setData: (kind: string, value: string) => data.set(kind, value), clearData: () => data.clear(), types: ["text/plain"], files: [], items: [] },
    }));
    return data.get("text/plain");
  };
  /** The end at the `skip`th `char`, for a drag written out. */
  const inside = (char: string, skip = 0) => {
    const read = readAt(editor.view, position)!;
    return { pos: position, inside: { ...read, end: read.reading.ink.filter((ink) => ink.char === char)[skip]!.end! } };
  };
  const drag = (anchor: Point, head: Point) => act(() => editor.view.dispatch(editor.state.tr.setSelection(selectionBetween(editor.state.doc, anchor, head))));
  return { editor, surface, tex, select, inside, drag, press, clipboard, changes, quoted, position: () => position, replace: (text: string) => rerender(view(text)) };
}

afterEach(cleanup);

// jsdom cannot compute the style of KaTeX's MathML, which the drawn highlight walks past.
const computedStyle = window.getComputedStyle.bind(window);
window.getComputedStyle = (element, pseudo) => computedStyle(element.namespaceURI === "http://www.w3.org/1998/Math/MathML" ? element.closest("span")! : element, pseudo);

/** jsdom lays nothing out: each symbol of a formula stands in a column of its own, in the page's order. */
function layOutSymbols() {
  Range.prototype.getClientRects ??= () => [] as unknown as DOMRectList;
  const spy = vi.spyOn(Range.prototype, "getClientRects").mockImplementation(function (this: Range) {
    const drawing = this.startContainer.parentElement?.closest(".katex-html");
    if (!drawing) return [] as unknown as DOMRectList;
    const before = document.createRange();
    before.setStart(drawing, 0);
    before.setEnd(this.startContainer, this.startOffset);
    return [new DOMRect(before.toString().length * 10, 0, 10, 10)] as unknown as DOMRectList;
  });
  /** The middle of the `skip`th `char` of the first formula. */
  const at = (char: string, skip = 0) => {
    const drawing = document.querySelector(".lx-md-math .katex-html")!;
    let at = -1;
    for (let found = 0; found <= skip; found += 1) at = drawing.textContent!.indexOf(char, at + 1);
    return { clientX: at * 10 + 5, clientY: 5, button: 0 };
  };
  return { at, restore: () => spy.mockRestore() };
}

/** Make a comment on what is selected. */
async function commentOnSelection() {
  fireEvent.click(await screen.findByRole("button", { name: "Comment" }));
  const composer = await screen.findByRole("dialog", { name: "Add comment" });
  fireEvent.change(within(composer).getByRole("textbox", { name: "Comment" }), { target: { value: "why" } });
  fireEvent.click(within(composer).getByRole("button", { name: "Add comment" }));
}

const reported = () => vi.fn<NonNullable<Props["onCreateComment"]>>((_from, _to, _body, report) => report(null));

describe("a selected piece of a formula", () => {
  it("is what a copy takes and what the selection quotes", async () => {
    const { select, clipboard, quoted } = await open();
    select("+", "C");
    expect(clipboard("copy")).toBe("$+ 117.8\\,C$");
    await waitFor(() => expect(quoted.at(-1)).toBe("+ 117.8\\,C"));
  });

  it("is all that Backspace removes", async () => {
    const { tex, select, press } = await open();
    select("−", "0");
    press("Backspace");
    expect(tex()).toBe("L = 1.65 + 117.8\\,C^{.0966}");
  });

  it("is still all that Backspace removes after moving the row into a checklist", async () => {
    const { surface, select, press, changes } = await open({
      text: "- a\n  - solve $x+y$\n- b\n  - [ ] next",
      listFolds: { folds: [], onChange: vi.fn() },
    });
    select("x", "x");
    act(() => void fireEvent.keyDown(surface(), { key: "ArrowDown", ctrlKey: true, shiftKey: true }));
    await waitFor(() => expect(changes.at(-1)).toBe("- a\n- b\n  - solve $x+y$\n  - [ ] next"));
    press("Backspace");
    await waitFor(() => expect(changes.at(-1)).toBe("- a\n- b\n  - solve $+y$\n  - [ ] next"));
  });

  it("is all that a cut removes", async () => {
    const { tex, select, clipboard } = await open();
    select("+", "8", 0);
    clipboard("cut");
    expect(tex()).toBe("L = 1.65 \\,C^{-0.0966}");
  });

  it("opens the field instead of leaving an exponent without its base", async () => {
    const { tex, select, press, clipboard } = await open();
    select("C", "C");
    press("Backspace");
    await waitFor(() => expect(field()).toHaveFocus());
    expect(tex()).toBe(TEX);
    expect(field()!.value.slice(field()!.selectionStart!, field()!.selectionEnd!)).toBe("C");
    act(() => void fireEvent.keyDown(field()!, { key: "Escape" }));
    select("C", "C");
    expect(clipboard("cut")).toBe("$C$");
    expect(tex()).toBe(TEX);
  });

  it("keeps the prime when its letter alone is typed over, cut or deleted", async () => {
    const { tex, select, press, clipboard, changes } = await open({ text: "设 $L'=x$ 为真。" });
    select("L", "L");
    // Without the letter the prime would move to what stands before it: nothing is removed, and the field shows the piece.
    press("Backspace");
    expect(tex()).toBe("L'=x");
    await waitFor(() => expect([field()?.selectionStart, field()?.selectionEnd]).toEqual([0, 1]));
    fireEvent.keyDown(field()!, { key: "Escape" });
    select("L", "L");
    expect(clipboard("cut")).toBe("$L$");
    expect(tex()).toBe("L'=x");
    await waitFor(() => expect(field()).not.toBeNull());
    fireEvent.keyDown(field()!, { key: "Escape" });
    select("L", "L");
    clipboard("paste", "M");
    await waitFor(() => expect(field()?.value).toBe("M'=x"));
    fireEvent.keyDown(field()!, { key: "Enter" });
    expect(tex()).toBe("M'=x");
    // One change for the whole replacement, so one undo brings the formula back.
    await waitFor(() => expect(changes).toEqual(["设 $M'=x$ 为真。"]));
  });

  it("is replaced in the field by what is typed, and Escape keeps the formula as it was", async () => {
    const { tex, select, press, changes } = await open();
    select("1", "5");
    press("9");
    await waitFor(() => expect(field()).toHaveValue("L = 9 + 117.8\\,C^{-0.0966}"));
    expect(tex()).toBe(TEX);
    await waitFor(() => expect(field()).toHaveFocus());
    act(() => void fireEvent.keyDown(field()!, { key: "Escape" }));
    await waitFor(() => expect(field()).not.toBeInTheDocument());
    expect(tex()).toBe(TEX);
    expect(changes).toEqual([]);
  });

  it("is replaced by a paste without its dollars, and Enter keeps it", async () => {
    const { tex, select, clipboard } = await open();
    select("1", "5");
    clipboard("paste", "$\\alpha$");
    await waitFor(() => expect(field()).toHaveValue("L = \\alpha + 117.8\\,C^{-0.0966}"));
    act(() => void fireEvent.keyDown(field()!, { key: "Enter" }));
    expect(tex()).toBe("L = \\alpha + 117.8\\,C^{-0.0966}");
  });

  // The ask: a note's position and quote are the selected LaTeX; its color covers the whole formula.
  it("is where a new comment is placed and what it quotes", async () => {
    const onCreateComment = reported();
    const { editor, select } = await open({ onCreateComment });
    act(() => editor.view.focus());
    select("+", "C");
    await commentOnSelection();
    const from = TEXT.indexOf("+ 117.8");
    expect(onCreateComment).toHaveBeenCalledWith(from, from + "+ 117.8\\,C".length, "why", expect.any(Function), undefined);
  });

  it.each([
    ["an inline formula", TEXT, "117.8", ".lx-md-comment .lx-md-math, .lx-md-math.lx-md-comment"],
    ["a display formula", "前\n\n$$\na+b\n$$\n\n后", "a+b", ".lx-md-math-block.lx-md-comment, .lx-md-comment .lx-md-math-block"],
  ])("colors %s whole once a note on a piece of it is saved", async (_name, text, quote, colored) => {
    const from = text.indexOf(quote);
    await open({ text, editorComments: [comment(from, quote)] });
    await waitFor(() => expect(document.querySelector(colored)).not.toBeNull());
  });

  // A numbered note on a display formula is its frame (spec R-SRC-7), on a piece of it too.
  it("frames a display formula under a numbered note on a piece of it", async () => {
    await open({ text: "前\n\n$$\na+b\n$$\n\n后", editorComments: [{ ...comment(7, "+b"), number: 1 }] });
    await waitFor(() => expect(document.querySelector(".lx-md-comment-block")?.querySelector(".katex") ?? null).not.toBeNull());
  });

  // Adding a note moves no text: an empty anchor between two blocks would be a line of its own.
  it.each([
    ["starts in a display formula", "+b\n$$\n\n后", 0],
    ["ends in a display formula", "前\n\n$$\na", 1],
  ])("frames the formula of a numbered note that %s, under one number", async (_name, quote, anchors) => {
    const text = "前\n\n$$\na+b\n$$\n\n后 c+d";
    await open({ text, editorComments: [{ ...comment(text.indexOf(quote), quote), number: 1 }] });
    await waitFor(() => expect(document.querySelector(".lx-md-comment-block")?.querySelector(".katex") ?? null).not.toBeNull());
    expect(document.querySelectorAll(".lx-md-annotation-anchor")).toHaveLength(anchors);
    expect(document.querySelectorAll(".ProseMirror :is([data-lx-comment-pin], [data-lx-comment-block][data-annotation-number])")).toHaveLength(1);
  });

  it("lists the note whose number it shows first on a formula two notes share", async () => {
    const text = "前\n\n$$\na+b\n$$\n\n后";
    const note = (id: string, number: number, quote: string) => ({ ...comment(text.indexOf(quote), quote), id, number });
    await open({ text, editorComments: [note("passing", 1, "前\n\n$$\na"), note("own", 2, "+b")] });
    await waitFor(() => expect(document.querySelector("[data-lx-comment-block]")).toHaveAttribute("data-lx-comment-block", "own passing"));
    expect(document.querySelector("[data-lx-comment-block]")).toHaveAttribute("data-annotation-number", "2");
  });

  // The controls make way for a number beside the block (spec R-SRC-7); a frame alone has none.
  it("keeps a block's controls by it when its frame carries no number", async () => {
    const text = "前\n\n$$\na+b\n$$\n\n后";
    const { editor } = await open({ text, editorComments: [{ ...comment(text.indexOf("前"), "前\n\n$$\na"), number: 1 }] });
    await waitFor(() => expect(document.querySelector(".lx-md-comment-block")).not.toBeNull());
    const blocks = [...editor.view.dom.querySelectorAll(":scope > p, :scope > .react-renderer")];
    const spies = blocks.map((block, at) => vi.spyOn(block, "getBoundingClientRect").mockReturnValue(new DOMRect(100, 100 * at, 400, 40)));
    fireEvent.mouseMove(blocks[1]!, { clientX: 150, clientY: 110 });
    await waitFor(() => expect(document.querySelector(".lx-md-block-controls")).not.toBeNull());
    expect(document.querySelector(".lx-md-block-controls")).not.toHaveAttribute("data-pinned");
    for (const spy of spies) spy.mockRestore();
  });

  // A passage from the text into a formula can be a whole long document: under its last block is off the window.
  it.each([
    ["starts in the formula", "under it", true],
    ["ends in the formula", "by its first line", false],
  ])("opens the composer for a passage that %s %s", async (name, _where, under) => {
    const { inside, drag, editor } = await open({ text: "前\n\n$$\na+b\n$$\n\n后", onCreateComment: reported() });
    act(() => editor.view.focus());
    const block = editor.view.dom.querySelector(".lx-md-math-block")!.closest(".ProseMirror > *")!;
    const spies = [
      vi.spyOn(block, "getBoundingClientRect").mockReturnValue(new DOMRect(100, 300, 400, 40)),
      // A window with no size would flip the composer over whatever it stands under.
      vi.spyOn(document.documentElement, "clientHeight", "get").mockReturnValue(768),
      vi.spyOn(document.documentElement, "clientWidth", "get").mockReturnValue(1024),
    ];
    if (name === "starts in the formula") drag(inside("b"), { pos: editor.state.doc.content.size - 1 });
    else drag({ pos: 1 }, inside("a"));
    fireEvent.click(await screen.findByRole("button", { name: "Comment" }));
    const composer = await screen.findByRole("dialog", { name: "Add comment" });
    await waitFor(() => expect(composer.style.top).not.toBe(""));
    // 346: the formula's box ends at 340, and the composer stands 6 under it.
    expect(composer.style.top === "346px").toBe(under);
    for (const spy of spies) spy.mockRestore();
  });

  it("can be dragged again after a deletion, and after its undo", async () => {
    const { select, press, clipboard, replace, changes } = await open();
    select("−", "0");
    press("Backspace");
    // The host owns history: it keeps the change, and its undo hands the old file back.
    await waitFor(() => expect(changes).toHaveLength(1));
    select("+", "C");
    expect(clipboard("copy")).toBe("$+ 117.8\\,C$");
    replace(changes[0]!);
    replace(TEXT);
    await waitFor(() => expect(document.querySelector(".lx-md-math")!.textContent).toContain("−0.0966"));
    select("+", "C");
    expect(clipboard("copy")).toBe("$+ 117.8\\,C$");
  });

  it("is both sides of a drag from the text right before the formula", async () => {
    const { inside, drag, position, clipboard } = await open();
    drag({ pos: position() }, inside("L"));
    expect(clipboard("copy")).toBe("$L$");
    drag(inside("L"), { pos: position() });
    expect(clipboard("copy")).toBe("$L$");
  });

  it("is the whole fraction when a drag from outside stops in its denominator", async () => {
    const { inside, drag, clipboard } = await open({ text: "前 $\\frac{a}{b}+c$ 后" });
    drag({ pos: 1 }, inside("b"));
    expect(clipboard("copy")).toBe("前 $\\frac{a}{b}$");
  });

  it("stays on a selected formula when a screenshot is pasted", async () => {
    const onImportAsset = vi.fn(async () => "assets/shot.png");
    const { editor, select, tex, surface } = await open({ onImportAsset });
    select("C", "C");
    fireEvent.paste(surface(), { clipboardData: { files: [new File(["image"], "shot.png", { type: "image/png" })], items: [], types: ["Files"], getData: () => "" } });
    await waitFor(() => expect(editor.view.dom.querySelector("img")).not.toBeNull());
    expect(tex()).toBe(TEX);
  });

  it("is one symbol, not the formula, where what stays spells all", async () => {
    const { select, press, tex } = await open({ text: "值 $allx$" });
    select("x", "x");
    press("Backspace");
    expect(tex()).toBe("all");
  });

  it("leaves a display formula written with \\[ \\] as one", async () => {
    const { select, press, changes } = await open({ text: "\\[ab\\]\n" });
    select("b", "b");
    press("Backspace");
    await waitFor(() => expect(changes.at(-1)).toBe("\\[a\\]\n"));
  });

  it("is not all of a display formula that an input method composes over, with no line of text beside it", async () => {
    const { select, tex, surface, editor } = await open({ text: "$$\na+b\n$$\n" });
    select("a", "a");
    act(() => void fireEvent.compositionStart(surface()));
    act(() => void fireEvent.compositionEnd(surface(), { data: "x" }));
    await waitFor(() => expect(field()).toHaveValue("x+b"));
    expect(tex()).toBe("a+b");
    expect(editor.state.doc.childCount).toBe(1);
  });

  it("keeps both sides of a pasted command apart from the letters around it", async () => {
    const { select, clipboard } = await open({ text: "值 $xy$" });
    select("x", "x");
    clipboard("paste", "\\alpha");
    await waitFor(() => expect(field()).toHaveValue("\\alpha y"));
  });

  // The ask: ⇧⌘C gives words only.
  it("copies as symbols with Shift and Mod, past a formula with nothing in it", async () => {
    vi.mocked(writeText).mockClear();
    const { editor, surface } = await open({ text: "值 $a+b$ 和 $c$" });
    let last = -1;
    editor.state.doc.descendants((node, offset) => {
      if (node.type.name === "latticeMath") last = offset;
    });
    act(() => editor.view.dispatch(editor.state.tr.setNodeMarkup(last, null, { tex: "", source: null })));
    act(() => void editor.commands.selectAll());
    act(() => void fireEvent.keyDown(surface(), { key: "c", metaKey: true, shiftKey: true }));
    expect(writeText).toHaveBeenLastCalledWith("值 a + b 和 ");
  });

  // The spec's read-only row: the same selection, and a double-click takes the symbol.
  it("is dragged, double-clicked and copied on a read-only page", async () => {
    const { at, restore } = layOutSymbols();
    const { clipboard } = await open({ editable: false });
    const formula = document.querySelector(".lx-md-math .katex-html")!;
    fireEvent.mouseDown(formula, at("1"));
    act(() => void fireEvent.mouseMove(formula, { ...at("5"), buttons: 1 }));
    act(() => void fireEvent.mouseUp(formula, at("5")));
    expect(clipboard("copy")).toBe("$1.65$");
    expect(formulaPassageWithin(document.body)!.text).toBe("$1.65$");
    act(() => void fireEvent.mouseDown(formula, { ...at("C"), detail: 2 }));
    act(() => void fireEvent.mouseUp(formula, { ...at("C"), detail: 2 }));
    expect(clipboard("copy")).toBe("$C$");
    restore();
  });

  // The ask: a note's position and quote are the selected LaTeX, however the file writes its lines.
  it.each([
    ["a formula on several lines of a list, in a CRLF file", "- 项\r\n\r\n  $$\r\n  a+b\r\n  +c\r\n  $$\r\n", "b", "c", "b\r\n  +c"],
    ["a formula on several lines of a quote", "> $$\n> a+b\n> +c\n> $$\n", "b", "c", "b\n> +c"],
  ])("is quoted exactly in %s", async (_name, text, first, last, quote) => {
    const onCreateComment = reported();
    const { editor, select } = await open({ text, onCreateComment });
    act(() => editor.view.focus());
    select(first, last);
    await commentOnSelection();
    const from = text.indexOf(quote);
    expect(onCreateComment).toHaveBeenCalledWith(from, from + quote.length, "why", expect.any(Function), undefined);
  });

  it.each([
    ["ends in a formula that ends its line", "前文\n\n值 $ab$\n", "a", "from the text above", 0, "a"],
    ["starts in a formula that starts its line", "$ab$ 尾\n\n后文\n", "b", "to the text below", "后文", "b"],
  ])("is not widened to the whole formula when a comment %s", async (_name, text, symbol, way, other, edge) => {
    const onCreateComment = reported();
    const { editor, inside, drag } = await open({ text, onCreateComment });
    act(() => editor.view.focus());
    if (way === "from the text above") drag({ pos: 1 }, inside(symbol));
    else drag(inside(symbol), { pos: editor.state.doc.content.size - 1 });
    await commentOnSelection();
    const from = typeof other === "number" ? other : text.indexOf(edge);
    const to = typeof other === "number" ? text.indexOf(edge) + 1 : text.indexOf(other) + other.length;
    expect(onCreateComment).toHaveBeenCalledWith(from, to, "why", expect.any(Function), undefined);
  });

  it("is found for a comment after part of the formula was deleted", async () => {
    const onCreateComment = reported();
    const { editor, select, press, changes } = await open({ text: "值 $abc$ 与 $abc$ 了\n", onCreateComment });
    act(() => editor.view.focus());
    select("c", "c");
    press("Backspace");
    await waitFor(() => expect(changes.at(-1)).toBe("值 $ab$ 与 $abc$ 了\n"));
    select("b", "b");
    await commentOnSelection();
    expect(onCreateComment).toHaveBeenCalledWith(4, 5, "why", expect.any(Function), undefined);
  });

  // The file may not write the edited formula as `$…$` on one bare line: a list or a quote starts its lines with their
  // marks, and a digit after it takes `\(…\)`.
  it.each([
    ["a display formula in a list, before one spelled as it was", "- 项\n\n  $$\n  abc\n  $$\n\n- 又\n\n  $$\n  abc\n  $$\n"],
    ["a display formula in a quote", "> $$\n> abc\n> $$\n"],
    // With no words beside it to place the note by, the formula's own lines have to be found.
    ["an inline formula over two lines of a quote", "> $a\n> bc$\n"],
    ["a formula a digit follows, which the file writes with \\( \\), before one spelled $ab$", "值 \\(abc\\)3 与 $ab$ 了\n"],
  ])("is found for a comment after a deletion in %s", async (_name, text) => {
    const onCreateComment = reported();
    const { editor, select, press, changes } = await open({ text, onCreateComment });
    act(() => editor.view.focus());
    select("c", "c");
    press("Backspace");
    await waitFor(() => expect(changes).toHaveLength(1));
    select("b", "b");
    await commentOnSelection();
    const from = changes[0]!.indexOf("b");
    expect(onCreateComment).toHaveBeenCalledWith(from, from + 1, "why", expect.any(Function), undefined);
  });

  it("is the whole formula where its symbols cannot be matched", async () => {
    const { editor, position, drag, clipboard } = await open({ text: "值 $\\def\\a{b}\\a c$" });
    expect(readAt(editor.view, position())).toBeNull();
    drag({ pos: position(), inside: "whole" }, { pos: position(), inside: "whole" });
    expect(clipboard("copy")).toBe("$\\def\\a{b}\\a c$");
  });

  it("opens the complete editor from a formula in a large read-only paper", async () => {
    const text = [TEXT, ...Array.from({ length: 130 }, (_value, index) => `第 ${index} 段`)].join("\n\n");
    render(<LatticeVisualMarkdownEditor text={text} activePath="paper.md" editable={false} onChangeMarkdown={() => true} onUndo={() => true} onRedo={() => true} />);
    const passive = await screen.findByRole("document", { name: "Visual Markdown editor" });
    await waitFor(() => expect(passive.querySelector(".lx-md-math .katex")).not.toBeNull());
    fireEvent.mouseDown(passive.querySelector(".lx-md-math .katex")!);
    await waitFor(() => expect(screen.queryByRole("document", { name: "Visual Markdown editor" })).not.toBeInTheDocument());
  });

  it("leaves a formula in a link to the link in a large read-only paper", async () => {
    const text = ["见 [$x+y$](https://arxiv.org/abs/2401.00001)", ...Array.from({ length: 130 }, (_value, index) => `第 ${index} 段`)].join("\n\n");
    render(<LatticeVisualMarkdownEditor text={text} activePath="paper.md" editable={false} onChangeMarkdown={() => true} onUndo={() => true} onRedo={() => true} />);
    const passive = await screen.findByRole("document", { name: "Visual Markdown editor" });
    await waitFor(() => expect(passive.querySelector("a .lx-md-math .katex")).not.toBeNull());
    // jsdom has no hit testing, which the press the link keeps asks for.
    document.elementFromPoint ??= () => null;
    fireEvent.mouseDown(passive.querySelector("a .lx-md-math .katex")!);
    fireEvent.click(passive.querySelector("a .lx-md-math .katex")!);
    await waitFor(() => expect(openUrl).toHaveBeenCalledWith("https://arxiv.org/abs/2401.00001"));
  });
});
