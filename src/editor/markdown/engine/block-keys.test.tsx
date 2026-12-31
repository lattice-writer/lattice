/**
 * Selecting and copying blocks as a reader does it: Escape and the arrows, ⌘D,
 * ⌥ on a drag and on the plus (spec R-CHR-5, R-CHR-5a). The bytes a copy
 * writes, over every block and place, are block-copy.bounded.test.ts's.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { NodeSelection, TextSelection } from "@tiptap/pm/state";
import type { Editor } from "@tiptap/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { dispatchBlocks } from "./block-copy";
import { moveRun, runAt } from "./block-move";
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

describe("a selected block across a host undo", () => {
  function mount(text: string) {
    const onChange = vi.fn((_markdown: string, _previous: string) => true);
    const props = { activePath: "notes.md", onChangeMarkdown: onChange, onUndo: vi.fn(() => true), onRedo: vi.fn(() => true) };
    const view = render(<LatticeVisualMarkdownEditor text={text} {...props} />);
    const { editor } = surface();
    const show = (next: string) => view.rerender(<LatticeVisualMarkdownEditor text={next} {...props} />);
    async function undo(restored: string) {
      press("z", { ctrlKey: true });
      expect(props.onUndo).toHaveBeenCalledTimes(1);
      const previous = editor.state.doc;
      show(restored);
      await waitFor(() => expect(editor.state.doc).not.toBe(previous));
    }
    return { editor, onChange, show, undo, onRedo: props.onRedo };
  }

  it.each([
    ["B", "B", "A\n\nB", "A\n\nB\n\nB"],
    ["B", "Intro\n\nB", "Intro\n\nA\n\nB", "Intro\n\nA\n\nB\n\nB"],
    ["B", "- B\n- C", "- A\n- B\n- C", "- A\n- B\n- B\n- C"],
    ["B", "- top\n  - B", "- top\n  - A\n  - B", "- top\n  - A\n  - B\n  - B"],
    ["B", "- A\n- B", "- B", "- B\n- B"],
    ["B", "- B", "- B\n- A", "- B\n- B\n- A"],
    ["B", "- [x] B", "- [ ] B", "- [ ] B\n- [ ] B"],
    ["B", "- B\n\n~~~py\nx\n~~~", "- A\n- B\n\n~~~~py\nx\n~~~~", "- A\n- B\n- B\n\n~~~~py\nx\n~~~~"],
    ["B", "- [ ] B", "- [x] B\n- [ ] B", "- [x] B\n- [ ] B\n- [ ] B"],
    ["B", "- top\n  - [X] B", "- top\n  - [x] B\n  - [X] B", "- top\n  - [x] B\n  - [X] B\n  - [X] B"],
    ["A", "- A\n- B\n\n---", "- A\n\nB\n\n---", "- A\n- A\n\nB\n\n---"],
    ["A", "- A\n- B\n\nEnd", "- A\n\nB\n\nEnd", "- A\n- A\n\nB\n\nEnd"],
    ["B", "- A\n- B", "A\n\n- B", "A\n\n- B\n- B"],
    ["B", "- A\n- B", "- A\n\nMiddle\n\n- B", "- A\n\nMiddle\n\n- B\n- B"],
    ["B", "- A\n\nMiddle\n\n- B", "- A\n- B", "- A\n- B\n- B"],
    ["A", "- top\n  - A\n  - B", "- top\n  - A\n\n  Middle\n\n  - B", "- top\n  - A\n  - A\n\n  Middle\n\n  - B"],
    ["B", "- Parent\n  - B\n- Other\n  - B", "- Other\n  - B\n- Parent\n  - B", "- Other\n  - B\n- Parent\n  - B\n  - B"],
    ["B", "- [x] P\n  - B\n- [ ] P\n  - B", "- [ ] P\n  - B\n- [x] P\n  - B", "- [ ] P\n  - B\n- [x] P\n  - B\n  - B"],
  ])("duplicates %s after the host changes %j to %j", async (chosen, before, after, expected) => {
    const { editor, onChange, undo } = mount(before);
    caretIn(chosen);
    press("Escape");
    expect(selected()).toEqual([chosen]);
    const type = (editor.state.selection as NodeSelection).node.type.name;
    await undo(after);
    expect(onChange).not.toHaveBeenCalled();
    expect(selected()).toEqual([chosen]);
    expect((editor.state.selection as NodeSelection).node.type.name).toBe(type);
    press("d", { ctrlKey: true });
    await written(onChange, expected);
    expect(onChange).toHaveBeenCalledTimes(1);
    expect(onChange).toHaveBeenCalledWith(expected, after);
  });

  it("keeps A's image selected when undo swaps two tasks back", async () => {
    const before = "- [x] ![B](b.png)\n- [ ] ![A](a.png)";
    const moved = "- [ ] ![A](a.png)\n- [x] ![B](b.png)";
    const { editor, onChange, show, undo } = mount(before);
    const original = editor.state.doc;
    // Inside the list, second task and its first paragraph.
    act(() => void editor.commands.setNodeSelection(original.child(0).child(0).nodeSize + 3));
    expect((editor.state.selection as NodeSelection).node.attrs.src).toBe("a.png");
    press("ArrowUp", { ctrlKey: true, shiftKey: true });
    await written(onChange, moved);
    expect((editor.state.selection as NodeSelection).node.attrs.src).toBe("a.png");
    show(moved);
    await undo(before);
    expect(editor.state.doc.eq(original)).toBe(true);
    expect((editor.state.selection as NodeSelection).node.attrs.src).toBe("a.png");
    expect(onChange.mock.calls).toEqual([[moved, before]]);
    press("d", { ctrlKey: true });
    await written(onChange, `${before}\n- [ ] ![A](a.png)`);
  });

  it.each([
    ["1. B\n- B", "- B\n- B", false, "1. B\n2. B\n- B"],
    ["- B\n- A\n- B", "- A\n- B\n- B", false, "- B\n- B\n- A\n- B"],
    ["- B\n- A\n- B", "- A\n- B\n- B", true, "- B\n- A\n- B\n- B"],
  ] as const)("follows the same row through a drag from %j to %j and undo (step up: %s)", async (before, moved, step, expected) => {
    const { editor, onChange, show, undo } = mount(before);
    caretIn("B");
    press("Escape");
    act(() => {
      dispatchBlocks(editor, (state) => {
        const list = state.doc.lastChild!;
        return moveRun(state, runAt(state, state.selection.from), {
          kind: "slot", listPos: state.doc.content.size - list.nodeSize, index: list.childCount,
        });
      });
    });
    await written(onChange, moved);
    show(moved);
    if (step) press("ArrowUp");
    await undo(before);
    expect(selected()).toEqual(["B"]);
    press("d", { ctrlKey: true });
    await written(onChange, expected);
    expect(onChange.mock.calls).toEqual([[moved, before], [expected, before]]);
  });

  it("deletes the same B after dragging it to the start, undoing and redoing", async () => {
    const before = "- A\n- B\n- B";
    const moved = "- B\n- A\n- B";
    const { editor, onChange, show, undo, onRedo } = mount(before);
    act(() => { editor.commands.focus("end"); });
    press("Escape");
    act(() => {
      dispatchBlocks(editor, (state) => moveRun(state, runAt(state, state.selection.from), { kind: "slot", listPos: 0, index: 0 }));
    });
    await written(onChange, moved);
    show(moved);
    await undo(before);
    expect(editor.state.selection.$from.index()).toBe(2);
    press("z", { ctrlKey: true, shiftKey: true });
    expect(onRedo).toHaveBeenCalledTimes(1);
    show(moved);
    await waitFor(() => expect(editor.state.doc.textContent).toBe("BAB"));
    expect(selected()).toEqual(["B"]);
    expect(onChange.mock.calls).toEqual([[moved, before]]);
    press("Delete");
    await written(onChange, "- A\n- B");
  });

  it.each([
    ["- A\n\n---", "- A\n- A\n\n---", false],
    ["- A\n- A", "- A\n- A\n- A", false],
    ["- A\n  - B\n\n- A\n  - B", "- A\n  - B\n\n- A\n  - B\n\n- A\n  - B", true],
  ] as const)("does not select a neighbour when undo removes the selected copy in %j", async (before, copied, child) => {
    const { editor, onChange, show, undo } = mount(before);
    caretIn("A");
    press("Escape");
    press("d", { ctrlKey: true });
    await written(onChange, copied);
    expect(editor.state.selection.$from.index()).toBe(1);
    show(copied);
    if (child) {
      press("ArrowDown");
      expect(selected()).toEqual(["B"]);
    }
    await undo(before);
    expect(editor.state.selection).toBeInstanceOf(TextSelection);
    press("d", { ctrlKey: true });
    expect(onChange.mock.calls).toEqual([[copied, before]]);
  });

  it.each([
    ["- Parent\n  - B\n- Other\n  - B", "- Other\n  - B"],
    ["- Parent\n  - B\n- Other\n  - B", "- Other\n  - B\n- New\n  - B"],
    ["- [x] Parent\n  - B\n- [ ] Parent\n  - B", "- [ ] Parent\n  - B\n- [x] New\n  - B"],
    ["- One\n- B\n\n---\n\n- Two\n- B", "- Two\n- B\n\n---\n\n- One\n- B"],
    ["- B\n- One\n\n---\n\n- B\n- Two", "- B\n- Two\n\n---\n\n- B\n- One"],
  ])("does not select the other parent's identical row in %j after undo to %j", async (before, after) => {
    const { onChange, undo } = mount(before);
    caretIn("B");
    press("Escape");
    expect(selected()).toEqual(["B"]);
    await undo(after);
    expect(selected()).toBeNull();
    press("d", { ctrlKey: true });
    expect(onChange).not.toHaveBeenCalled();
  });

  it.each([
    ['<iframe src="one.html" height="300"></iframe>', '<iframe src="one.html"></iframe>', 0],
    ['<img src="a.png" alt="A" width="300" />', "![A](a.png)", 1],
    ["```html w=300px page=600px\nHi\n```", "```html\nHi\n```", 0],
  ] as const)("still copies the selected media after undoing the size in %j", async (before, after, at) => {
    const { editor, onChange, undo } = mount(before);
    act(() => void editor.commands.setNodeSelection(at));
    await undo(after);
    expect(editor.state.selection).toBeInstanceOf(NodeSelection);
    expect((editor.state.selection as NodeSelection).node).toBe(editor.state.doc.nodeAt(at));
    expect(onChange).not.toHaveBeenCalled();
    press("d", { ctrlKey: true });
    expect(onChange.mock.calls).toEqual([[`${after}\n\n${after}`, after]]);
  });

  it.each([
    '<iframe src="one.html" width="500"></iframe>',
    '```html title="one.html"\nHi\n```',
  ])("does not treat a different page in place of %j as a resize", async (page) => {
    const { editor, onChange, undo } = mount(page);
    act(() => void editor.commands.setNodeSelection(0));
    expect(selected()).toEqual([page.startsWith("<") ? page : "Hi"]);
    await undo(page.replace("one.html", "two.html"));
    expect(selected()).toBeNull();
    press("d", { ctrlKey: true });
    expect(onChange).not.toHaveBeenCalled();
  });

  it("leaves the caret beside the rule when it is all that remains", async () => {
    const { editor, onChange, undo } = mount("A\n\n---");
    caretIn("A");
    press("Escape");
    expect(selected()).toEqual(["A"]);
    await undo("---");
    expect(editor.state.selection.empty).toBe(true);
    expect(editor.state.selection.from).toBe(0);
    press("d", { ctrlKey: true });
    expect(editor.state.doc.childCount).toBe(1);
    expect(onChange).not.toHaveBeenCalled();
  });

  it.each([
    ["A\n\nB", "B"],
    ["- A\n- B", "- B"],
    ["A", "B"],
    ["- A", "- B"],
    ["A\n\n---\n\nB", "---\n\nB"],
    ["B\n\n---\n\nA", "B\n\n---"],
  ])("does not hand a deleted A's selection to its replacement or neighbour in %j", async (before, after) => {
    const { editor, onChange, undo } = mount(before);
    caretIn("A");
    press("Escape");
    expect(selected()).toEqual(["A"]);
    await undo(after);
    expect(editor.state.doc.textContent).toBe("B");
    expect(selected()).toBeNull();
    expect(editor.state.selection.empty).toBe(true);
    press("d", { ctrlKey: true });
    expect(editor.state.doc.textContent).toBe("B");
    expect(onChange).not.toHaveBeenCalled();
  });

  it.each([
    ["- B", "- B\n- B"],
    ["- X\n- B", "- X\n- B\n- B"],
    ["- X\n- A\n  - B", "- X\n- A\n  - B\n- C\n  - B"],
  ])("does not transfer a removed row to an identical one in the unchanged prefix of %j", async (after, before) => {
    const { editor, onChange, undo } = mount(before);
    act(() => { editor.commands.focus("end"); });
    press("Escape");
    expect(selected()).toEqual(["B"]);
    await undo(after);
    expect(selected()).toBeNull();
    press("d", { ctrlKey: true });
    expect(onChange).not.toHaveBeenCalled();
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
