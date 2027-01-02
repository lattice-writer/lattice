/**
 * A press on an inline formula (R-INL-2) in the real editor: no native
 * selection starts inside the atom, the release without a drag selects the
 * formula and opens its field, and the click that follows leaves it open. A
 * drag is a selection and opens nothing.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { NodeSelection, TextSelection } from "@tiptap/pm/state";
import type { Editor } from "@tiptap/react";
import { afterEach, describe, expect, it } from "vitest";
import { LatticeVisualMarkdownEditor } from "./lattice-visual-editor";

const surface = () => screen.getByRole("textbox", { name: "Markdown document editor" }) as HTMLElement & { editor: Editor };
const formulaField = () => screen.queryByRole("textbox", { name: "Formula" });
const settle = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

async function renderFormula(text: string) {
  render(<LatticeVisualMarkdownEditor text={text} activePath="notes.md" onChangeMarkdown={() => true} onUndo={() => true} onRedo={() => true} />);
  await waitFor(() => expect(surface().querySelector(".lx-md-math .katex")).not.toBeNull());
  const { editor } = surface();
  let position = -1;
  editor.state.doc.descendants((node, offset) => {
    if (node.type.name === "latticeMath" && position < 0) position = offset;
  });
  return { editor, position, glyph: surface().querySelector<HTMLElement>(".lx-md-math .katex")! };
}

afterEach(() => {
  cleanup();
  Reflect.deleteProperty(document, "elementFromPoint");
});

describe("pressing an inline formula", () => {
  it("opens the field on release and keeps it open through the click", async () => {
    const { editor, position, glyph } = await renderFormula("拆成两件事： `cnt` 字典管次数（$O(1)$） + `arr` 有序列表管大小顺序。");
    // Prevented, so the browser starts no native selection inside the atom.
    expect(fireEvent.mouseDown(glyph, { button: 0 })).toBe(false);
    expect(formulaField()).not.toBeInTheDocument();
    fireEvent.mouseUp(glyph, { button: 0 });
    expect(editor.state.selection).toBeInstanceOf(NodeSelection);
    expect(editor.state.selection.from).toBe(position);
    await waitFor(() => expect(formulaField()).toHaveFocus());
    fireEvent.click(glyph, { button: 0 });
    await settle(50);
    expect(formulaField()).toHaveFocus();
    expect(editor.state.selection).toBeInstanceOf(NodeSelection);
    expect(editor.state.selection.from).toBe(position);
    // A second press on the selected formula leaves its open field alone.
    expect(fireEvent.mouseDown(glyph, { button: 0 })).toBe(false);
    await settle(50);
    expect(formulaField()).toHaveFocus();
  });

  it("extends the selection on a Shift-press on the formula, and leaves a press beside it to the editor", async () => {
    const { editor, position, glyph } = await renderFormula("Before $x^2$ after.");
    act(() => editor.view.dispatch(editor.state.tr.setSelection(TextSelection.create(editor.state.doc, 2))));
    // ProseMirror's own press handling hit-tests the point; jsdom has no layout to hit.
    const under = (element: Element | null) => Object.defineProperty(document, "elementFromPoint", { configurable: true, value: () => element });
    under(glyph);
    expect(fireEvent.mouseDown(glyph, { button: 0, shiftKey: true })).toBe(false);
    fireEvent.mouseUp(glyph, { button: 0, shiftKey: true });
    expect([editor.state.selection.from, editor.state.selection.to]).toEqual([2, position + 1]);
    under(null);
    const paragraph = surface().querySelector("p")!;
    expect(fireEvent.mouseDown(paragraph, { button: 0 })).toBe(true);
    fireEvent.mouseUp(paragraph, { button: 0 });
    expect(editor.state.selection).not.toBeInstanceOf(NodeSelection);
    expect(formulaField()).not.toBeInTheDocument();
  });
});
