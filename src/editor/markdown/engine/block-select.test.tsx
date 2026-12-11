/**
 * Selecting a block from its grip (captain's trial feedback): the block, not
 * a run of text, is selected; it is drawn as one box outset 4px; a table
 * selects whole; the toolbar offers what applies to the whole block.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { CellSelection } from "@tiptap/pm/tables";
import { NodeSelection } from "@tiptap/pm/state";
import type { Editor } from "@tiptap/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { VisualMarkdownEditorProps } from "../visual-editor-props";
import { selectedBlockBox } from "./drawn-selection";
import { LatticeVisualMarkdownEditor } from "./lattice-visual-editor";

vi.mock("@tauri-apps/api/core", async (importOriginal) => ({ ...(await importOriginal<typeof import("@tauri-apps/api/core")>()), invoke: vi.fn() }));

const surface = () => screen.getByRole("textbox", { name: /Markdown document editor|Markdown 文档编辑器/ }) as HTMLElement & { editor: Editor };

function renderEditor(text: string, props: Partial<VisualMarkdownEditorProps> = {}) {
  const onChange = vi.fn<VisualMarkdownEditorProps["onChangeMarkdown"]>(() => true);
  render(<LatticeVisualMarkdownEditor text={text} activePath="notes.md" onChangeMarkdown={onChange} onUndo={() => true} onRedo={() => true} {...props} />);
  return { onChange, editor: surface().editor };
}

function selectBlock(editor: Editor, name: string) {
  let position = -1;
  editor.state.doc.forEach((node, offset) => {
    if (position < 0 && node.type.name === name) position = offset;
  });
  act(() => {
    editor.view.focus();
    editor.view.dispatch(editor.state.tr.setSelection(NodeSelection.create(editor.state.doc, position)));
  });
}

const labels = () => within(screen.getByRole("toolbar", { name: "Formatting" })).queryAllByRole("button").map((button) => button.getAttribute("aria-label"));

afterEach(cleanup);

describe("selecting a block", () => {
  it("keeps a table selected whole, and a drag across cells stays a cell selection", () => {
    const { editor } = renderEditor("| a | b |\n| - | - |\n| c | d |");
    selectBlock(editor, "table");
    const selection = editor.state.selection;
    expect(selection).toBeInstanceOf(NodeSelection);
    // Header row included: the node is the whole table, first cell through last.
    expect((selection as NodeSelection).node.type.name).toBe("table");
    expect(selection.from).toBe(0);
    expect(selection.to).toBe(editor.state.doc.firstChild!.nodeSize);
    const cells: number[] = [];
    editor.state.doc.descendants((node, pos) => {
      if (node.type.name === "tableCell" || node.type.name === "tableHeader") cells.push(pos);
    });
    act(() => {
      editor.view.dispatch(editor.state.tr.setSelection(new CellSelection(editor.state.doc.resolve(cells[0]), editor.state.doc.resolve(cells[3]))));
    });
    expect(editor.state.selection).toBeInstanceOf(CellSelection);
  });

  it("draws a selected block as one box and no text highlight", async () => {
    const { editor } = renderEditor("Hello world");
    selectBlock(editor, "paragraph");
    await waitFor(() => expect(editor.view.dom).toHaveAttribute("data-drawn-node"));
    expect(editor.view.dom).not.toHaveAttribute("data-drawn-selection");
    const box = editor.view.dom.parentElement!.querySelector<HTMLElement>(".lx-md-selection-node")!;
    expect(box.hidden).toBe(false);
    act(() => {
      editor.view.dispatch(editor.state.tr.setSelection(NodeSelection.create(editor.state.doc, 0)).setMeta("x", 1));
      editor.commands.setTextSelection({ from: 1, to: 4 });
    });
    await waitFor(() => expect(editor.view.dom).not.toHaveAttribute("data-drawn-node"));
    expect(box.hidden).toBe(true);
  });
});

describe("selectedBlockBox", () => {
  const at = (element: HTMLElement, left: number, top: number, right: number, bottom: number) => {
    element.getBoundingClientRect = () => ({ left, top, right, bottom, width: right - left, height: bottom - top, x: left, y: top, toJSON: () => ({}) });
  };

  it("reaches 4px past a paragraph's border box on every side", () => {
    const paragraph = document.createElement("p");
    document.body.append(paragraph);
    at(paragraph, 100, 200, 500, 228);
    expect(selectedBlockBox(paragraph)).toEqual({ left: 96, top: 196, right: 504, bottom: 232 });
    paragraph.remove();
  });

  it("starts a list item's box at its bullet or number, the list's left padding, then outsets", () => {
    const list = document.createElement("ol");
    list.style.paddingLeft = "24px";
    const item = document.createElement("li");
    list.append(item);
    document.body.append(list);
    at(item, 124, 300, 500, 328);
    expect(selectedBlockBox(item)).toEqual({ left: 96, top: 296, right: 504, bottom: 332 });
    list.remove();
  });
});

describe("the toolbar for a selected block", () => {
  const props = { onCreateComment: vi.fn(), onViewInSource: vi.fn() };

  it("offers a paragraph the block type, text styles, comment and source, but no link, footnote or inline math", async () => {
    const { editor } = renderEditor("Hello world", props);
    selectBlock(editor, "paragraph");
    await screen.findByRole("toolbar", { name: "Formatting" });
    expect(labels()).toEqual(["Block type", "Bold", "Italic", "Underline", "Strikethrough", "Inline code", "Highlight", "Comment", "View in source Markdown"]);
  });

  it("puts bold on all of the block's text, not only a run of it", async () => {
    const { editor, onChange } = renderEditor("Hello *big* world", props);
    selectBlock(editor, "paragraph");
    fireEvent.click(await screen.findByRole("button", { name: "Bold" }));
    await waitFor(() => expect(onChange).toHaveBeenCalledWith("**Hello *big* world**", "Hello *big* world"));
    expect(editor.state.selection).toBeInstanceOf(NodeSelection);
  });

  it("offers a code block and a table only comment and source", async () => {
    const code = renderEditor("```js\nlet a = 1;\n```", props);
    selectBlock(code.editor, "codeBlock");
    await screen.findByRole("toolbar", { name: "Formatting" });
    expect(labels()).toEqual(["Comment", "View in source Markdown"]);
    cleanup();
    const table = renderEditor("| a | b |\n| - | - |\n| c | d |", props);
    selectBlock(table.editor, "table");
    await screen.findByRole("toolbar", { name: "Formatting" });
    expect(labels()).toEqual(["Comment", "View in source Markdown"]);
  });

  it("shows nothing for a code block when there is neither comment nor source to offer", async () => {
    const { editor } = renderEditor("```js\nlet a = 1;\n```", {});
    selectBlock(editor, "codeBlock");
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(screen.queryByRole("toolbar", { name: "Formatting" })).toBeNull();
  });
});

describe("the table handle's icon centering", () => {
  it("fits the icon exactly in the handle's shorter content dimension, so grid centering leaves no slack on that axis", async () => {
    const { readFile } = await import("node:fs/promises");
    const path = await import("node:path");
    const css = await readFile(path.join(process.cwd(), "src/editor/markdown/engine/lattice-visual-blocks.css"), "utf8");
    const tokens = await readFile(path.join(process.cwd(), "src/styles/foundations.css"), "utf8");
    const token = (name: string) => Number(tokens.match(new RegExp(`--${name}:\\s*(\\d+)px`))![1]);
    const iconPx = Number(css.match(/\.lx-md-table-handle svg \{ width: (\d+)px; height: (\d+)px; \}/)![1]);
    const border = 1; // .lx-md-table-handle's border-width, read above.
    // Column handle: width space-12, height space-6; row handle: the reverse.
    const columnContent = { width: token("space-12") - 2 * border, height: token("space-6") - 2 * border };
    const rowContent = { width: token("space-6") - 2 * border, height: token("space-12") - 2 * border };
    for (const content of [columnContent, rowContent]) {
      const short = Math.min(content.width, content.height);
      // The icon must not exceed the shorter axis: place-items: center then
      // centers it there with zero slack, so left/right (or top/bottom) match exactly.
      expect(iconPx).toBeLessThanOrEqual(short);
      expect(short - iconPx).toBeLessThanOrEqual(1); // at most a 0.5px gap on each side of that axis.
    }
  });
});
