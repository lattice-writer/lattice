/**
 * Editing around a selected piece of a formula, in the real editor (spec
 * R-INL-2, R-CHR-2). The ask: delete and cut take only the piece, typing and
 * pasting open the formula's field with the piece replaced, Escape discards,
 * no formula is ever lost, and the passage quoted is the selected LaTeX.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { Editor } from "@tiptap/react";
import { afterEach, describe, expect, it } from "vitest";
import { LatticeVisualMarkdownEditor } from "../lattice-visual-editor";
import type { EditorComment } from "../../../comments/editor-comment-data";
import { readAt } from "./formula-parts";
import { selectionBetween } from "./part-selection";

const TEXT = "用 dense 拟合 $L = 1.65 + 117.8\\,C^{-0.0966}$ 算的。";
const TEX = "L = 1.65 + 117.8\\,C^{-0.0966}";

const surface = () => screen.getByRole("textbox", { name: "Markdown document editor" }) as HTMLElement & { editor: Editor };
const field = () => screen.queryByRole("textbox", { name: "Formula" }) as HTMLInputElement | null;

async function open(comments?: EditorComment[]) {
  const changes: string[] = [];
  const quoted: string[] = [];
  render(<LatticeVisualMarkdownEditor text={TEXT} activePath="notes.md" editorComments={comments} onSelectionMarkdown={(value) => quoted.push(value)}
    onChangeMarkdown={(next) => { changes.push(next); return true; }} onUndo={() => true} onRedo={() => true} />);
  await waitFor(() => expect(surface().querySelector(".lx-md-math .katex")).not.toBeNull());
  const { editor } = surface();
  let position = -1;
  editor.state.doc.descendants((node, offset) => {
    if (node.type.name === "latticeMath") position = offset;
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
  return { editor, tex, select, press, clipboard, changes, quoted };
}

afterEach(cleanup);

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

  it("colors the whole formula for a note on it", async () => {
    const from = TEXT.indexOf("117.8");
    await open([{ id: "c1", path: "notes.md", from, to: from + 5, quote: "117.8", prefix: "", suffix: "", body: "why", authorId: "u", authorName: "Reader", resolved: false, replies: [], createdAt: "2026-12-30T09:00:00Z", updatedAt: "2026-12-30T09:00:00Z" }]);
    await waitFor(() => expect(surface().querySelector(".lx-md-comment .lx-md-math, .lx-md-math.lx-md-comment")).not.toBeNull());
  });
});
