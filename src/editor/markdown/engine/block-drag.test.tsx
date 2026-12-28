/**
 * Dragging blocks and the grip's menu, driven as a reader drives them (spec
 * R-CHR-5, R-FMT-16).
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { NodeSelection, TextSelection } from "@tiptap/pm/state";
import type { Editor } from "@tiptap/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { VisualMarkdownEditorProps } from "../visual-editor-props";
import { moveRun, runAt, type Drop } from "./block-move";
import { selectBlocks } from "./block-selection";
import { keptFolds, listFoldsKey } from "./list-fold-model";
import { LatticeVisualMarkdownEditor } from "./lattice-visual-editor";
import { zoomTo } from "./list-zoom";

vi.mock("@tauri-apps/api/core", async (importOriginal) => ({ ...(await importOriginal<typeof import("@tauri-apps/api/core")>()), invoke: vi.fn() }));

const surface = () => screen.getByRole("textbox", { name: "Markdown document editor" }) as HTMLElement & { editor: Editor };
const setRect = (element: Element, rect: DOMRect) => vi.spyOn(element, "getBoundingClientRect").mockReturnValue(rect);

function renderEditor(text: string, listFolds?: VisualMarkdownEditorProps["listFolds"]) {
  const onChange = vi.fn((_markdown: string, _previous: string) => true);
  render(<LatticeVisualMarkdownEditor text={text} activePath="notes.md" onChangeMarkdown={onChange} onUndo={() => true} onRedo={() => true} listFolds={listFolds} />);
  return onChange;
}

/** The blocks of the page, 28px tall with 12px between, from 100 down; a list's items fill its box the same way. */
function place(): HTMLElement[] {
  setRect(surface(), new DOMRect(100, 80, 400, 400));
  const blocks = [...surface().children] as HTMLElement[];
  blocks.forEach((block, index) => setRect(block, new DOMRect(100, 100 + index * 40, 400, 28)));
  return blocks;
}

async function gripAt(y: number, name = "Select block") {
  fireEvent.mouseMove(surface(), { clientX: 60, clientY: y });
  return screen.findByRole("button", { name });
}

const pressGrip = (grip: HTMLElement) => {
  fireEvent.pointerDown(grip, { button: 0, clientY: 0 });
  fireEvent.pointerUp(window, { clientY: 0 });
};

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

describe("dragging a block", () => {
  // LATT-967's brief: "按 Esc 或指针被取消时不移动任何东西".
  it.each(["Escape", "pointercancel"])("changes nothing when the drag ends with %s", async (end) => {
    const onChange = renderEditor("First\n\nSecond\n\nThird");
    place();
    fireEvent.pointerDown(await gripAt(110), { button: 0, clientX: 60, clientY: 110 });
    fireEvent.pointerMove(window, { clientX: 60, clientY: 208, buttons: 1 });
    expect(document.querySelector<HTMLElement>(".lx-md-drop-line")!.hidden).toBe(false);
    if (end === "Escape") fireEvent.keyDown(window, { key: "Escape" });
    else fireEvent.pointerCancel(window);
    fireEvent.pointerUp(window, { clientX: 60, clientY: 208 });
    expect(document.querySelector(".lx-md-drag-ghost, .lx-md-drop-line")).toBeNull();
    expect([...surface().children].map((block) => block.textContent)).toEqual(["First", "Second", "Third"]);
    expect(onChange).not.toHaveBeenCalled();
  });

  // The captain's "图片也是一个 block，相当于可以对图片进行拖动".
  it("drags an image by the picture itself, past the blocks above it", async () => {
    const onChange = renderEditor("First\n\nSecond\n\n![A plot](plot.png)");
    const blocks = place();
    const frame = await waitFor(() => blocks[2]!.querySelector<HTMLElement>(".lx-md-image-frame") ?? Promise.reject(new Error("not drawn")));
    fireEvent.pointerDown(frame, { button: 0, clientX: 150, clientY: 190 });
    fireEvent.pointerMove(window, { clientX: 150, clientY: 92, buttons: 1 });
    fireEvent.pointerUp(window, { clientX: 150, clientY: 92 });
    await waitFor(() => expect(onChange.mock.lastCall?.[0]).toBe("![A plot](plot.png)\n\nFirst\n\nSecond"));
    expect(onChange).toHaveBeenCalledTimes(1);
  });

  // The captain chose that a list's first row drags the whole list, so a checklist's first item is dragged by its box.
  it("drags a task item by its box without ticking it", async () => {
    const onChange = renderEditor("- [ ] one\n- [ ] two");
    await waitFor(() => expect(surface().querySelector("li input")).not.toBeNull());
    place();
    const items = [...surface().querySelectorAll<HTMLElement>("li")];
    items.forEach((item, index) => {
      setRect(item, new DOMRect(120, 100 + index * 32, 380, 28));
      setRect(item.querySelector("p")!, new DOMRect(150, 100 + index * 32, 350, 28));
    });
    setRect(surface().querySelector("ul")!, new DOMRect(100, 100, 400, 60));
    const box = items[0]!.querySelector<HTMLInputElement>("input")!;
    fireEvent.pointerDown(box, { button: 0, clientX: 125, clientY: 110 });
    fireEvent.pointerMove(window, { clientX: 125, clientY: 170, buttons: 1 });
    fireEvent.pointerUp(window, { clientX: 125, clientY: 170 });
    fireEvent.click(box);
    await waitFor(() => expect(onChange.mock.lastCall?.[0]).toBe("- [ ] two\n- [ ] one"));
    expect(onChange).toHaveBeenCalledTimes(1);
  });
});

const nodePos = (editor: Editor, text: string) => {
  let found = -1;
  editor.state.doc.descendants((node, pos) => {
    if (found < 0 && node.isTextblock && node.textContent === text) found = pos;
    return found < 0;
  });
  return found;
};

const dragTo = (from: Element, start: { clientX: number; clientY: number }, end: { clientX: number; clientY: number }) => {
  fireEvent.pointerDown(from, { button: 0, ...start });
  fireEvent.pointerMove(window, { ...end, buttons: 1 });
  fireEvent.pointerUp(window, end);
};

const imageFrame = (within: Element) => waitFor(() => within.querySelector<HTMLElement>(".lx-md-image-frame") ?? Promise.reject(new Error("not drawn")));

// LATT-967's brief: "图片和 HTML 整块可拖", "列表项里的内容块可以拖进拖出".
describe("where a dragged block lands", () => {
  it("takes an emptied quote with the only image in it", async () => {
    const onChange = renderEditor("First\n\n> ![A plot](plot.png)");
    const blocks = place();
    dragTo(await imageFrame(blocks[1]!), { clientX: 150, clientY: 150 }, { clientX: 150, clientY: 92 });
    await waitFor(() => expect(onChange.mock.lastCall?.[0]).toBe("![A plot](plot.png)\n\nFirst"));
  });

  it("takes an image out of a table cell and leaves the cell", async () => {
    renderEditor("First\n\n| head |\n| --- |\n| ![A plot](plot.png) |");
    const blocks = place();
    dragTo(await imageFrame(blocks[1]!), { clientX: 150, clientY: 150 }, { clientX: 150, clientY: 92 });
    const { doc } = surface().editor.state;
    expect(doc.child(0).firstChild?.type.name).toBe("image");
    expect(doc.child(2).type.name).toBe("table");
    expect(doc.child(2).childCount).toBe(2);
    expect(doc.child(2).child(1).childCount).toBe(1);
    expect(doc.child(2).textContent).toBe("head");
  });

  it("leaves a footnote its label when its only image is dragged out", async () => {
    const onChange = renderEditor("First[^a]\n\n[^a]: ![A plot](plot.png)");
    const blocks = place();
    dragTo(await imageFrame(blocks[1]!), { clientX: 150, clientY: 150 }, { clientX: 150, clientY: 92 });
    await waitFor(() => expect(onChange.mock.lastCall?.[0]).toMatch(/^!\[A plot\]\(plot\.png\)\n\nFirst\[\^a\]\n\n\[\^a\]:/));
  });

  it("offers frontmatter no other place and no duplicate", async () => {
    const onChange = renderEditor("---\ntitle: x\n---\n\nFirst\n\nSecond");
    place();
    const grip = await gripAt(110);
    fireEvent.pointerDown(grip, { button: 0, clientX: 60, clientY: 110 });
    fireEvent.pointerMove(window, { clientX: 60, clientY: 208, buttons: 1 });
    expect(document.querySelector<HTMLElement>(".lx-md-drop-line")!.hidden).toBe(true);
    fireEvent.pointerUp(window, { clientX: 60, clientY: 208 });
    expect(onChange).not.toHaveBeenCalled();
    pressGrip(await gripAt(110));
    await screen.findByRole("menu");
    expect(screen.getByRole("menuitem", { name: "Delete" })).toBeInTheDocument();
    expect(screen.queryByRole("menuitem", { name: "Duplicate" })).toBeNull();
  });

  it("keeps a numbered list its own list when dropped beside a bulleted one", async () => {
    const onChange = renderEditor("- one\n- two\n\nBetween\n\n1. a\n2. b");
    const blocks = place();
    [...surface().querySelectorAll("li")].forEach((item, index) => {
      const top = index < 2 ? 100 + index * 14 : 180 + (index - 2) * 14;
      setRect(item, new DOMRect(120, top, 380, 14));
      setRect(item.querySelector("p")!, new DOMRect(120, top, 380, 14));
    });
    dragTo(await gripAt(184, "Select numbered list"), { clientX: 60, clientY: 184 }, { clientX: 60, clientY: blocks[0]!.getBoundingClientRect().top - 12 });
    await waitFor(() => expect(onChange.mock.lastCall?.[0]).toBe("1. a\n2. b\n\n- one\n- two\n\nBetween"));
  });

  it("stays inside the item the page is zoomed into", async () => {
    renderEditor("- top\n\n  first\n\n  second\n\n- other", { folds: [], onChange: vi.fn(), onZoom: vi.fn() });
    const { editor } = surface();
    act(() => { zoomTo(editor.view, 1); });
    setRect(surface(), new DOMRect(100, 80, 400, 400));
    setRect(surface().querySelector("ul")!, new DOMRect(100, 100, 400, 108));
    const item = surface().querySelector("li")!;
    setRect(item, new DOMRect(100, 100, 400, 108));
    const lines = [...item.querySelectorAll("p")];
    lines.forEach((line, index) => setRect(line, new DOMRect(100, 100 + index * 40, 400, 28)));
    dragTo(await gripAt(150), { clientX: 60, clientY: 150 }, { clientX: 60, clientY: 260 });
    const top = editor.state.doc.child(0).child(0);
    expect(top.textContent).toBe("topsecondfirst");
  });

  it("chooses the level from the right edge in right-to-left text", async () => {
    renderEditor("- item\n\nMoved");
    surface().style.direction = "rtl";
    setRect(surface(), new DOMRect(100, 80, 400, 400));
    setRect(surface().querySelector("ul")!, new DOMRect(100, 100, 400, 28));
    const item = surface().querySelector("li")!;
    setRect(item, new DOMRect(100, 100, 370, 28));
    setRect(item.querySelector("p")!, new DOMRect(100, 100, 370, 28));
    setRect(surface().children[1]!, new DOMRect(100, 140, 400, 28));
    dragTo(await gripAt(150), { clientX: 540, clientY: 150 }, { clientX: 510, clientY: 130 });
    expect(surface().editor.state.doc.child(0).child(0).textContent).toBe("itemMoved");
  });

  // The move is written from the file as it is; an edit still waiting to be published would make it rewrite the quote.
  it("publishes a waiting edit first, so a move inside a quote keeps a table's padding", async () => {
    const table = "> | Name   |   Score |\n> |:-------|--------:|\n> | delta  |       1 |";
    const onChange = renderEditor(`${table}\n>\n> ![A plot](plot.png)\n\nTail`);
    const blocks = place();
    const frame = await imageFrame(blocks[0]!);
    const quote = blocks[0]!;
    setRect(quote.querySelector("table")!.closest("blockquote > *")!, new DOMRect(120, 100, 380, 12));
    setRect(frame.closest("blockquote > *")!, new DOMRect(120, 114, 380, 14));
    const { editor } = surface();
    act(() => { editor.commands.insertContentAt(editor.state.doc.content.size - 1, "s"); });
    dragTo(frame, { clientX: 150, clientY: 120 }, { clientX: 150, clientY: 101 });
    await waitFor(() => expect(onChange.mock.lastCall?.[0]).toBe(`> ![A plot](plot.png)\n>\n${table}\n\nTails`));
  });
});

// LATT-967's brief: "按 Esc 或指针被取消时不移动任何东西", and nothing else on the page is affected by giving a drag up.
describe("giving a drag up", () => {
  const start = async () => {
    renderEditor("First\n\nSecond");
    place();
    fireEvent.pointerDown(await gripAt(110), { button: 0, clientX: 60, clientY: 110 });
    fireEvent.pointerMove(window, { clientX: 60, clientY: 168, buttons: 1 });
  };
  const nextClick = () => {
    const button = document.body.appendChild(document.createElement("button"));
    const clicked = vi.fn();
    button.addEventListener("click", clicked);
    fireEvent.pointerDown(button, { button: 0 });
    fireEvent.pointerUp(button);
    fireEvent.click(button);
    button.remove();
    return clicked;
  };

  it("leaves the next click alone after a cancelled pointer", async () => {
    await start();
    fireEvent.pointerCancel(window);
    expect(nextClick()).toHaveBeenCalled();
  });

  it("takes the click of the button still held at Escape, and no later one", async () => {
    await start();
    fireEvent.keyDown(window, { key: "Escape" });
    const held = vi.fn();
    window.addEventListener("click", held, { once: true });
    fireEvent.pointerUp(window);
    fireEvent.click(document.body);
    expect(held).not.toHaveBeenCalled();
    window.removeEventListener("click", held);
    expect(nextClick()).toHaveBeenCalled();
  });

  it("forgets a release that never arrived", async () => {
    await start();
    fireEvent.keyDown(window, { key: "Escape" });
    expect(nextClick()).toHaveBeenCalled();
  });

  it.each([
    ["a press with Control held", { ctrlKey: true }, 1],
    ["a release that never arrives", {}, 0],
  ])("drags nothing after %s", async (_name, press, buttons) => {
    renderEditor("First\n\n![A plot](plot.png)");
    const blocks = place();
    fireEvent.pointerDown(await imageFrame(blocks[1]!), { button: 0, clientX: 150, clientY: 150, ...press });
    fireEvent.pointerMove(window, { clientX: 150, clientY: 92, buttons });
    expect(document.querySelector(".lx-md-drag-ghost")).toBeNull();
    fireEvent.pointerUp(window, { clientX: 150, clientY: 92 });
    expect(surface().editor.state.doc.child(0).textContent).toBe("First");
  });
});

// The captain chose that the first row's grip drags the whole list, and asked for a grip on every other row.
describe("a list's grips (R-CHR-5)", () => {
  it.each(["ltr", "rtl"])("offers the whole list on its first row and the item on later rows (%s)", async (direction) => {
    renderEditor("Before\n\n98. Alpha\n99. Bravo\n100. Charlie\n\nAfter", { folds: [], onChange: vi.fn(), onZoom: vi.fn() });
    const { editor } = surface();
    surface().style.direction = direction;
    const list = surface().querySelector("ol")!;
    const items = [...list.children] as HTMLElement[];
    setRect(surface().children[0]!, new DOMRect(100, 80, 400, 28));
    setRect(list, new DOMRect(100, 120, 400, 120));
    setRect(surface().children[2]!, new DOMRect(100, 260, 400, 28));
    items.forEach((item, index) => {
      setRect(item, new DOMRect(140, 120 + index * 36, 320, 28));
      setRect(item.querySelector("p")!, new DOMRect(140, 120 + index * 36, 320, 28));
    });
    const gutterX = direction === "rtl" ? 480 : 120;
    for (const [y, name, selected] of [[130, "Select numbered list", "orderedList"], [170, "Select list item", "listItem"], [210, "Select list item", "listItem"]] as const) {
      fireEvent.mouseMove(list, { clientX: gutterX, clientY: y });
      pressGrip(await screen.findByRole("button", { name }));
      expect(screen.getAllByRole("button", { name: "Add block below" })).toHaveLength(1);
      expect((editor.state.selection as NodeSelection).node?.type.name).toBe(selected);
      fireEvent.keyDown(screen.getByRole("menu"), { key: "Escape" });
    }
  });
});

// LATT-967's brief: "点拖动条选中这一块并打开菜单：复制一份、变成其他类型、选中整个列表、删除".
describe("the grip's menu", () => {
  const open = async (text: string, y: number, name?: string) => {
    const onChange = renderEditor(text);
    place();
    fireEvent.pointerDown(await gripAt(y, name), { button: 0, clientY: y });
    fireEvent.pointerUp(window, { clientY: y });
    await screen.findByRole("menu");
    return onChange;
  };
  const pick = (name: string) => fireEvent.click(screen.getByRole("menuitem", { name }));

  it.each([
    ["Duplicate", "First\n\nSecond\n\nSecond"],
    ["Delete", "First"],
  ])("%s acts on the block clicked", async (item, written) => {
    const onChange = await open("First\n\nSecond", 150);
    pick(item);
    await waitFor(() => expect(onChange.mock.lastCall?.[0]).toBe(written));
  });

  it("turns the block into another type", async () => {
    const onChange = await open("First\n\nSecond", 150);
    pick("Turn into…");
    pick("Heading 2");
    await waitFor(() => expect(onChange.mock.lastCall?.[0]).toBe("First\n\n## Second"));
  });

  it("selects the whole quote from a block inside it", async () => {
    renderEditor("> one\n>\n> two");
    setRect(surface(), new DOMRect(100, 80, 400, 400));
    setRect(surface().children[0]!, new DOMRect(100, 100, 400, 68));
    [...surface().querySelectorAll("blockquote > p")].forEach((line, index) => setRect(line, new DOMRect(120, 100 + index * 40, 380, 28)));
    pressGrip(await gripAt(150));
    fireEvent.click(await screen.findByRole("menuitem", { name: "Select whole quote" }));
    expect((surface().editor.state.selection as NodeSelection).node?.type.name).toBe("blockquote");
  });

  it("gives the list of types the keyboard", async () => {
    await open("First\n\nSecond", 150);
    const turn = screen.getByRole("menuitem", { name: "Turn into…" });
    act(() => turn.focus());
    fireEvent.keyDown(turn, { key: "Enter" });
    await waitFor(() => expect(document.activeElement?.getAttribute("role")).toBe("menuitem"));
    expect(document.activeElement).toBe(screen.getAllByRole("menuitem")[0]);
  });

  // Items selected in one copy are not selected in the other.
  it("duplicates into blocks of their own", async () => {
    await open("> - a\n> - b", 110);
    pick("Duplicate");
    const { editor } = surface();
    const item = (copy: number) => {
      const found: number[] = [];
      editor.state.doc.descendants((node, pos) => {
        if (node.type.name === "listItem") found.push(pos);
      });
      return found[copy * 2]!;
    };
    act(() => { editor.view.dispatch(editor.state.tr.setSelection(TextSelection.create(editor.state.doc, nodePos(editor, "a") + 1, nodePos(editor, "b") + 2))); });
    const run = runAt(editor.state, item(1));
    expect([run.first, run.last]).toEqual([0, 0]);
  });

  it("offers a list's whole list actions from its first row", async () => {
    const onChange = renderEditor("First\n\n- one\n- two");
    place();
    [...surface().querySelectorAll("li")].forEach((item, index) => {
      setRect(item, new DOMRect(120, 140 + index * 32, 380, 28));
      setRect(item.querySelector("p")!, new DOMRect(120, 140 + index * 32, 380, 28));
    });
    fireEvent.pointerDown(await gripAt(150, "Select bulleted list"), { button: 0, clientY: 150 });
    fireEvent.pointerUp(window, { clientY: 150 });
    await screen.findByRole("menu");
    expect(screen.queryByRole("menuitem", { name: "Select whole list" })).toBeNull();
    pick("Delete");
    await waitFor(() => expect(onChange.mock.lastCall?.[0]).toBe("First"));
  });
});

// The first mate's report after LATT-962: a file opening with HTML still turned it into source, and the page
// jumped, on a press on the blank room of a code block's header. Keeping the press from the editor keeps it unfocused.
describe("a press on a block's header", () => {
  it("does not reach the text", async () => {
    renderEditor("<div>figure</div>\n\n```js\nx\n```");
    const header = await waitFor(() => surface().querySelector(".lx-md-code-header") ?? Promise.reject(new Error("not drawn")));
    expect(fireEvent.mouseDown(header)).toBe(false);
  });
});

// LATT-967: a drag moves blocks; a folded item, moved or not, stays folded, also where lists join behind it.
describe("folds where a move joins lists", () => {
  const between = "- alpha\n\n1. one\n\n   - sub\n\n- bravo\n\ntail";
  const cases: [string, string, (editor: Editor) => Drop, boolean][] = [
    ["a numbered list leaves from between two bulleted ones", between, (editor) => ({ kind: "gap", pos: editor.state.doc.content.size }), false],
    ["a numbered item lands in the bulleted list below", between, (editor) => ({ kind: "slot", listPos: nodePos(editor, "bravo") - 2, index: 1 }), false],
    ["selected blocks that start with a list land after a list", "- alpha\n\nmid\n\n- one\n  - sub\n\ntail", (editor) => ({ kind: "gap", pos: editor.state.doc.child(0).nodeSize }), true],
  ];

  it.each(cases)("keeps the fold when %s", (_name, text, drop, together) => {
    renderEditor(text, { folds: [], onChange: vi.fn(), onZoom: vi.fn() });
    const editor = surface().editor;
    const item = nodePos(editor, "one") - 1;
    act(() => { editor.view.dispatch(editor.state.tr.setMeta(listFoldsKey, { folded: [item] })); });
    if (together) {
      const from = item - 1;
      act(() => { editor.view.dispatch(editor.state.tr.setSelection(selectBlocks(editor.state.doc, from, editor.state.doc.content.size)!)); });
    }
    const transaction = moveRun(editor.state, runAt(editor.state, together ? item - 1 : item), drop(editor))!;
    act(() => { editor.view.dispatch(transaction); });
    const folded = keptFolds(editor.state).map((pos) => editor.state.doc.nodeAt(pos)?.firstChild?.textContent);
    expect(folded).toEqual(["one"]);
  });
});
