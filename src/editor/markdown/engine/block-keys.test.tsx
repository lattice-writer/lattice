/**
 * Selecting and copying blocks as a reader does it: Escape and the arrows, ⌘D,
 * ⌥ on a drag and on the plus (spec R-CHR-5, R-CHR-5a). The bytes a copy
 * writes, over every block and place, are block-copy.bounded.test.ts's.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { NodeSelection } from "@tiptap/pm/state";
import type { Editor } from "@tiptap/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { BlockSelection, selectedBlocks } from "./block-selection";
import { LatticeVisualMarkdownEditor } from "./lattice-visual-editor";

vi.mock("@tauri-apps/api/core", async (importOriginal) => ({ ...(await importOriginal<typeof import("@tauri-apps/api/core")>()), invoke: vi.fn() }));

const surface = () => screen.getByRole("textbox", { name: "Markdown document editor" }) as HTMLElement & { editor: Editor };
const setRect = (element: Element, rect: DOMRect) => vi.spyOn(element, "getBoundingClientRect").mockReturnValue(rect);

function renderEditor(text: string) {
  const onChange = vi.fn((_markdown: string, _previous: string) => true);
  render(<LatticeVisualMarkdownEditor text={text} activePath="notes.md" onChangeMarkdown={onChange} onUndo={() => true} onRedo={() => true} />);
  return onChange;
}

/** jsdom is not a Mac, so the shortcuts' ⌘ is Ctrl here. */
const press = (key: string, modifiers: { ctrlKey?: boolean; shiftKey?: boolean } = {}) =>
  act(() => void fireEvent.keyDown(surface(), { key, ...modifiers }));

const caretIn = (text: string) => act(() => {
  const { editor } = surface();
  let found = -1;
  editor.state.doc.descendants((node, pos) => {
    if (found < 0 && node.isTextblock && node.textContent === text) found = pos;
    return found < 0;
  });
  editor.commands.setTextSelection(found + 1);
});

/** The text of the blocks selected as blocks; null with a caret. */
function selected(): string[] | null {
  const { selection } = surface().editor.state;
  if (selection instanceof BlockSelection) return selectedBlocks(selection)!.map((block) => block.node.textContent);
  return selection instanceof NodeSelection ? [selection.node.textContent] : null;
}

const written = (onChange: ReturnType<typeof renderEditor>, markdown: string) =>
  waitFor(() => expect(onChange.mock.lastCall?.[0]).toBe(markdown));

/** The blocks of the page, 28px tall with 12px between, from 100 down. */
function place(): HTMLElement[] {
  setRect(surface(), new DOMRect(100, 80, 400, 400));
  const blocks = [...surface().children] as HTMLElement[];
  blocks.forEach((block, index) => setRect(block, new DOMRect(100, 100 + index * 40, 400, 28)));
  return blocks;
}

async function control(y: number, name: string) {
  fireEvent.mouseMove(surface(), { clientX: 60, clientY: y });
  return screen.findByRole("button", { name });
}

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

// LATT-969's brief: "按 Esc 选中光标所在的块，再用 ↑↓ 换块、Shift 加选".
describe("selecting blocks by the keyboard", () => {
  it("selects the caret's item, walks and extends from it, and goes back to the text", () => {
    const onChange = renderEditor("Intro\n\n- one\n- two\n- three");
    caretIn("two");
    press("Escape");
    expect(selected()).toEqual(["two"]);
    press("ArrowDown");
    expect(selected()).toEqual(["three"]);
    press("ArrowUp");
    press("ArrowUp");
    expect(selected()).toEqual(["one"]);
    press("ArrowUp");
    expect(selected()).toEqual(["Intro"]);
    press("ArrowDown");
    press("ArrowDown");
    press("ArrowDown", { shiftKey: true });
    expect(selected()).toEqual(["two", "three"]);
    press("ArrowUp", { shiftKey: true });
    expect(selected()).toEqual(["two"]);
    press("Enter");
    expect(selected()).toBeNull();
    expect(surface().editor.state.selection.$from.parent.textContent).toBe("two");
    expect(surface().editor.state.selection.$from.parentOffset).toBe(3);
    expect(onChange).not.toHaveBeenCalled();
  });

  // The brief: "Esc 正在关闭菜单、弹窗或取消拖动时，先做那件事".
  it("closes the slash menu first and selects the block on the next Escape", async () => {
    renderEditor("Intro\n\nLast");
    caretIn("Last");
    act(() => void surface().editor.chain().setTextSelection(surface().editor.state.doc.content.size - 1).insertContent(" /").run());
    await screen.findByRole("listbox");
    press("Escape");
    await waitFor(() => expect(screen.queryByRole("listbox")).toBeNull());
    expect(selected()).toBeNull();
    press("Escape");
    expect(selected()).toEqual(["Last /"]);
  });
});

const TABLE = "| Name   |   Score |\n|:-------|--------:|\n| delta  |       1 |";
const FRAME = '<iframe src="https://example.com/frameone"   width="600"></iframe>';

// The brief: "⌘D 复制一份选中的块", "每次一次 ⌘Z 还原，复制出来的 HTML 和表格源码与原来一字不差". One
// publication is the one step the host's undo takes back.
describe("⌘D", () => {
  it.each([["a padded table", 1, TABLE], ["an HTML block", 2, FRAME]])("repeats %s as written, in one change", async (_name, index, block) => {
    const onChange = renderEditor(`Intro\n\n${TABLE}\n\n${FRAME}\n\nEnd`);
    const { doc } = surface().editor.state;
    let at = 0;
    for (let child = 0; child < index; child += 1) at += doc.child(child).nodeSize;
    act(() => void surface().editor.commands.setNodeSelection(at));
    press("d", { ctrlKey: true });
    const blocks = ["Intro", TABLE, FRAME, "End"];
    blocks.splice(index, 0, block);
    await written(onChange, blocks.join("\n\n"));
    expect(onChange).toHaveBeenCalledTimes(1);
  });

  it("repeats the items selected by the keyboard and selects the copies", async () => {
    const onChange = renderEditor("1. one\n2. two\n3. three");
    caretIn("one");
    press("Escape");
    // A first item selected is the item, not its list.
    press("ArrowDown", { shiftKey: true });
    press("d", { ctrlKey: true });
    await written(onChange, "1. one\n2. two\n3. one\n4. two\n5. three");
    expect(selected()).toEqual(["one", "two"]);
    expect(onChange).toHaveBeenCalledTimes(1);
  });

  it("repeats a selected image on its own line", async () => {
    const onChange = renderEditor("![A plot](plot.png)\n\nEnd");
    act(() => void surface().editor.commands.setNodeSelection(1));
    press("d", { ctrlKey: true });
    await written(onChange, "![A plot](plot.png)\n\n![A plot](plot.png)\n\nEnd");
  });

  it("copies a fence with both its outer indent and the code's own spaces", async () => {
    const block = "  ```py\n  if ok:\n      run()\n  ```";
    const onChange = renderEditor(block);
    act(() => void surface().editor.commands.setNodeSelection(0));
    press("d", { ctrlKey: true });
    await written(onChange, `${block}\n\n${block}`);
  });

  it("leaves a caret's text alone", () => {
    const onChange = renderEditor("Intro");
    caretIn("Intro");
    press("d", { ctrlKey: true });
    expect(onChange).not.toHaveBeenCalled();
    expect(surface().textContent).toBe("Intro");
  });
});

// The brief: "按住 ⌥ 拖动是复制，不是移动".
describe("dragging with ⌥ held", () => {
  it("copies the block to where it is dropped, in one change", async () => {
    const onChange = renderEditor(`${FRAME}\n\nSecond\n\nThird`);
    place();
    fireEvent.pointerDown(await control(110, "Select block"), { button: 0, clientX: 60, clientY: 110 });
    fireEvent.pointerMove(window, { clientX: 60, clientY: 208, buttons: 1, altKey: true });
    fireEvent.pointerUp(window, { clientX: 60, clientY: 208, altKey: true });
    await written(onChange, `${FRAME}\n\nSecond\n\nThird\n\n${FRAME}`);
    expect(onChange).toHaveBeenCalledTimes(1);
  });

  it("moves it when ⌥ is let go before the drop", async () => {
    const onChange = renderEditor("First\n\nSecond\n\nThird");
    place();
    fireEvent.pointerDown(await control(110, "Select block"), { button: 0, clientX: 60, clientY: 110 });
    fireEvent.pointerMove(window, { clientX: 60, clientY: 208, buttons: 1, altKey: true });
    fireEvent.pointerUp(window, { clientX: 60, clientY: 208 });
    await written(onChange, "Second\n\nThird\n\nFirst");
  });
});

// The brief: "按住 ⌥ 点加号，把新的一项加在上面".
describe("the plus with ⌥ held", () => {
  it("adds the new block above", async () => {
    renderEditor("First\n\nSecond");
    place();
    fireEvent.click(await control(150, "Add block below"), { altKey: true });
    const blocks = surface().editor.state.doc.children.map((block) => block.textContent);
    expect(blocks).toEqual(["First", "/", "Second"]);
  });

  it("adds the new item above a list item", async () => {
    renderEditor("- one\n- two");
    await waitFor(() => expect(surface().querySelectorAll("li")).toHaveLength(2));
    place();
    const items = [...surface().querySelectorAll<HTMLElement>("li")];
    items.forEach((item, index) => {
      setRect(item, new DOMRect(120, 100 + index * 32, 380, 28));
      setRect(item.querySelector("p")!, new DOMRect(150, 100 + index * 32, 350, 28));
    });
    setRect(surface().querySelector("ul")!, new DOMRect(100, 100, 400, 60));
    fireEvent.click(await control(142, "Add block below"), { altKey: true });
    const list = surface().editor.state.doc.child(0);
    expect(list.children.map((item) => item.textContent)).toEqual(["one", "/", "two"]);
  });
});
