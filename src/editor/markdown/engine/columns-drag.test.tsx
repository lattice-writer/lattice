/**
 * Blocks side by side, made by a drag as a reader does it.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { Editor } from "@tiptap/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { LatticeVisualMarkdownEditor } from "./lattice-visual-editor";
import { zoomTo } from "./list-zoom";

vi.mock("@tauri-apps/api/core", async (importOriginal) => ({ ...(await importOriginal<typeof import("@tauri-apps/api/core")>()), invoke: vi.fn() }));

const surface = () => screen.getByRole("textbox", { name: "Markdown document editor" }) as HTMLElement & { editor: Editor };
const setRect = (element: Element, rect: DOMRect) => vi.spyOn(element, "getBoundingClientRect").mockReturnValue(rect);

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

const cell = (body: string) => `<td valign="top" width="49%">\n\n${body}\n\n</td>`;
const rowOf = (left: string, right: string) => `<table><tr>\n${cell(left)}\n${cell(right)}\n</tr></table>`;

function renderEditor(text: string, listFolds?: { folds: []; onChange: () => void; onZoom: () => void }) {
  const onChange = vi.fn((_markdown: string, _previous: string) => true);
  render(<LatticeVisualMarkdownEditor text={text} activePath="notes.md" onChangeMarkdown={onChange} onUndo={() => true} onRedo={() => true} listFolds={listFolds} />);
  return onChange;
}

/** The page's blocks, 100px tall with 20 between, from 100 down. */
function place(blocks: Element[]) {
  setRect(surface(), new DOMRect(100, 80, 400, 600));
  blocks.forEach((block, index) => setRect(block, new DOMRect(100, 100 + index * 120, 400, 100)));
}

function drag(from: Element, [clientX, clientY]: [number, number], [x, y]: [number, number]) {
  fireEvent.pointerDown(from, { button: 0, clientX, clientY });
  fireEvent.pointerMove(window, { clientX: x, clientY: y, buttons: 1 });
  fireEvent.pointerUp(window, { clientX: x, clientY: y });
}

describe("blocks side by side", () => {
  // LATT-970: "把任何一块…拖到另一块的左右边，就左右分栏" and "分隔条细长，从最高那一栏的顶到底".
  it("stands a picture beside a paragraph in one change, with a line between them", async () => {
    const onChange = renderEditor("![a](a.png)\n\nRight text");
    await waitFor(() => expect(surface().querySelectorAll(".lx-md-image-frame")).toHaveLength(1));
    place([...surface().children]);
    const picture = surface().querySelector(".lx-md-image-frame")!;
    setRect(picture, new DOMRect(100, 100, 100, 100));

    fireEvent.pointerDown(picture, { button: 0, clientX: 150, clientY: 150 });
    fireEvent.pointerMove(window, { clientX: 495, clientY: 270, buttons: 1 });
    expect(document.querySelector(".lx-md-drop-line.is-side")).not.toBeNull();
    fireEvent.pointerUp(window, { clientX: 495, clientY: 270 });

    await waitFor(() => expect(onChange).toHaveBeenCalledTimes(1));
    expect(onChange.mock.lastCall![0]).toBe(rowOf("Right text", "![a](a.png)"));
    expect(screen.getAllByRole("separator", { name: "Resize the two beside this line" })).toHaveLength(1);
  });

  // The ask for embedded pages: they are only ever scaled whole, never across alone, in a column too.
  it("scales the page in a column with it, both widths and the page's size one change", async () => {
    // jsdom lays nothing out: a page's line is its column, whose share of the row's 400 px the frame's variables say.
    vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockImplementation(function (this: HTMLElement) {
      const frame = this.classList.contains("lx-md-fit") ? this.closest<HTMLElement>(".lx-md-columns-frame") : null;
      return frame ? 4 * Number(frame.style.getPropertyValue("--lx-col-2")) : 400;
    });
    const page = '<iframe src="p.html" width="100%" height="140"></iframe>';
    const onChange = renderEditor(rowOf("left", page));
    await waitFor(() => expect(surface().querySelectorAll(".lx-md-iframe")).toHaveLength(1));
    act(() => { window.dispatchEvent(new Event("resize")); });
    setRect(surface().querySelector(".lx-md-columns")!, new DOMRect(100, 100, 400, 100));
    drag(screen.getByRole("separator", { name: "Resize the two beside this line" }), [300, 150], [341, 150]);
    await waitFor(() => expect(onChange).toHaveBeenCalledTimes(1));
    // 41 of 400 px is ten hundredths of the line.
    expect(onChange.mock.lastCall![0]).toBe(rowOf("left", page.replace("></iframe>", ' data-page-width="196"></iframe>')).replace('"49%"', '"59%"').replace('"49%"', '"39%"'));
  });

  // The approved plan: a list's first item "只能拖数字或圆点" (or its box), up and down within its list.
  it("reorders a list by a task's box without standing the item beside the list", async () => {
    const onChange = renderEditor("- [ ] one\n- [ ] two");
    await waitFor(() => expect(surface().querySelectorAll("li")).toHaveLength(2));
    place([surface().querySelector("ul")!]);
    surface().querySelectorAll("li").forEach((item, index) => {
      setRect(item, new DOMRect(120, 100 + index * 50, 380, 50));
      setRect(item.querySelector("p")!, new DOMRect(150, 100 + index * 50, 350, 28));
    });
    drag(surface().querySelectorAll("li > label")[1]!, [110, 160], [110, 100]);
    await waitFor(() => expect(onChange.mock.lastCall?.[0]).toBe("- [ ] two\n- [ ] one"));
  });

  // The captain: "如何把右边这个图片、HTML 或者别的东西拖到另外一个位置呢"; LATT-970: "能拖到别的栏、排内别的位置".
  it("moves a block up inside the second column by the grip that stands before it", async () => {
    const onChange = renderEditor(rowOf("left", "one\n\ntwo"));
    await waitFor(() => expect(surface().querySelectorAll(".lx-md-column")).toHaveLength(2));
    place([surface().querySelector(".lx-md-columns-frame")!]);
    const [first, second] = [...surface().querySelectorAll(".lx-md-column")];
    setRect(first!, new DOMRect(100, 100, 188, 100));
    setRect(second!, new DOMRect(312, 100, 188, 100));
    setRect(first!.children[0]!, new DOMRect(100, 100, 188, 28));
    [...second!.children].forEach((block, index) => setRect(block, new DOMRect(312, 100 + index * 40, 188, 28)));
    fireEvent.mouseMove(surface(), { clientX: 400, clientY: 150 });
    drag(await screen.findByRole("button", { name: "Select block" }), [299, 150], [299, 101]);
    await waitFor(() => expect(onChange.mock.lastCall?.[0]).toBe(rowOf("left", "two\n\none")));
  });

  // The reviewer's card, answered "要，只和那一块并排": a block inside a list item takes only itself into the row.
  it("stands a picture beside a block inside a list item, and the list stays one", async () => {
    const onChange = renderEditor("- item\n\n  inner\n\n![a](a.png)");
    await waitFor(() => expect(surface().querySelectorAll(".lx-md-image-frame")).toHaveLength(1));
    place([...surface().children]);
    const item = surface().querySelector("li")!;
    setRect(item, new DOMRect(120, 100, 380, 100));
    setRect(item.querySelectorAll("p")[0]!, new DOMRect(130, 100, 370, 28));
    setRect(item.querySelectorAll("p")[1]!, new DOMRect(130, 140, 370, 28));
    const picture = surface().querySelector(".lx-md-image-frame")!;
    setRect(picture, new DOMRect(100, 220, 100, 100));
    drag(picture, [150, 270], [495, 150]);
    const row = rowOf("inner", "![a](a.png)").split("\n").map((line) => (line ? `  ${line}` : "")).join("\n");
    await waitFor(() => expect(onChange.mock.lastCall?.[0]).toBe(`- item\n\n${row}`));
  });

  // The plan: an outer edge takes the whole of a quote, whose first row is the quote's own, as its grip is.
  it("stands a picture beside a whole quote at its first row, not inside it", async () => {
    const onChange = renderEditor("> quoted\n\n![a](a.png)");
    await waitFor(() => expect(surface().querySelectorAll(".lx-md-image-frame")).toHaveLength(1));
    place([...surface().children]);
    setRect(surface().querySelector("blockquote > p")!, new DOMRect(120, 100, 380, 28));
    const picture = surface().querySelector(".lx-md-image-frame")!;
    setRect(picture, new DOMRect(100, 220, 100, 100));
    drag(picture, [150, 270], [495, 110]);
    await waitFor(() => expect(onChange.mock.lastCall?.[0]).toBe(rowOf("> quoted", "![a](a.png)")));
  });

  // R-CHR-5 and the plan: dragging a list item sideways picks its level; it never makes columns of a list.
  it("brings a nested item out by its bullet's level, not into a column beside its list", async () => {
    const onChange = renderEditor("- one\n  - two");
    await waitFor(() => expect(surface().querySelectorAll("li")).toHaveLength(2));
    place([surface().querySelector("ul")!]);
    const [outer, inner] = [...surface().querySelectorAll("li")];
    setRect(outer!, new DOMRect(120, 100, 380, 100));
    setRect(outer!.querySelector("p")!, new DOMRect(120, 100, 380, 28));
    setRect(inner!.parentElement!, new DOMRect(150, 140, 350, 28));
    setRect(inner!, new DOMRect(150, 140, 350, 28));
    setRect(inner!.querySelector("p")!, new DOMRect(150, 140, 350, 28));
    fireEvent.mouseMove(surface(), { clientX: 200, clientY: 154 });
    drag(await screen.findByRole("button", { name: /^Select/ }), [130, 154], [105, 154]);
    await waitFor(() => expect(onChange.mock.lastCall?.[0]).toBe("- one\n- two"));
  });

  it("indents a paragraph into a list at its foot, not into a column beside it", async () => {
    renderEditor("- item\n\nMoved");
    await waitFor(() => expect(surface().querySelectorAll("li")).toHaveLength(1));
    place([...surface().children]);
    setRect(surface().children[0]!, new DOMRect(100, 100, 400, 28));
    const item = surface().querySelector("li")!;
    setRect(item, new DOMRect(130, 100, 370, 28));
    setRect(item.querySelector("p")!, new DOMRect(130, 100, 370, 28));
    setRect(surface().children[1]!, new DOMRect(100, 140, 400, 28));
    fireEvent.mouseMove(surface(), { clientX: 300, clientY: 154 });
    drag(await screen.findByRole("button", { name: "Select block" }), [60, 154], [125, 124]);
    expect(surface().querySelector(".lx-md-column")).toBeNull();
    expect(surface().editor.state.doc.child(0).child(0).textContent).toBe("itemMoved");
  });

  // LATT-1032: "做不到的，编辑器就不提供这种落点". A multi-line formula reads as one only on the page.
  it("leaves a multi-line formula on the page where a paragraph would go into the list", async () => {
    const onChange = renderEditor("- item\n\n\\[\nx\n\\]");
    await waitFor(() => expect(surface().querySelectorAll("li")).toHaveLength(1));
    place([...surface().children]);
    setRect(surface().children[0]!, new DOMRect(100, 100, 400, 28));
    const item = surface().querySelector("li")!;
    setRect(item, new DOMRect(130, 100, 370, 28));
    setRect(item.querySelector("p")!, new DOMRect(130, 100, 370, 28));
    setRect(surface().children[1]!, new DOMRect(100, 140, 400, 28));
    fireEvent.mouseMove(surface(), { clientX: 300, clientY: 154 });
    const grip = await screen.findByRole("button", { name: "Select block" });
    fireEvent.pointerDown(grip, { button: 0, clientX: 60, clientY: 154 });
    fireEvent.pointerMove(window, { clientX: 125, clientY: 124, buttons: 1 });
    // The line starts at the page's edge, not the item's.
    expect(document.querySelector<HTMLElement>(".lx-md-drop-line")!.style.left).toBe("100px");
    fireEvent.pointerUp(window, { clientX: 125, clientY: 124 });
    expect(surface().editor.state.doc.child(0).child(0).childCount).toBe(1);
    expect(onChange).not.toHaveBeenCalled();
  });

  // LATT-970: "任何一块…拖到另一块的左右边，就左右分栏", a zoomed page included.
  it("stands two blocks side by side inside the item the page is zoomed into", async () => {
    const onChange = renderEditor("- top\n\n  first\n\n  second", { folds: [], onChange: vi.fn(), onZoom: vi.fn() });
    await waitFor(() => expect(surface().querySelectorAll("li p")).toHaveLength(3));
    act(() => { zoomTo(surface().editor.view, 1); });
    place([surface().querySelector("ul")!]);
    const item = surface().querySelector("li")!;
    setRect(item, new DOMRect(120, 100, 380, 108));
    [...item.querySelectorAll("p")].forEach((line, index) => setRect(line, new DOMRect(130, 100 + index * 40, 370, 28)));
    fireEvent.mouseMove(surface(), { clientX: 300, clientY: 194 });
    drag(await screen.findByRole("button", { name: "Select block" }), [60, 194], [495, 154]);
    const row = rowOf("first", "second").split("\n").map((line) => (line ? `  ${line}` : "")).join("\n");
    await waitFor(() => expect(onChange.mock.lastCall?.[0]).toBe(`- top\n\n${row}`));
  });

  /** A row whose second column holds `list`, its two items 28px tall from 100, a nested one 32px further in. */
  async function listInColumn(list: string) {
    const onChange = renderEditor(rowOf("left", list));
    await waitFor(() => expect(surface().querySelectorAll("li")).toHaveLength(2));
    place([surface().querySelector(".lx-md-columns-frame")!]);
    const [first, second] = [...surface().querySelectorAll(".lx-md-column")];
    setRect(first!, new DOMRect(100, 100, 188, 100));
    setRect(second!, new DOMRect(312, 100, 188, 100));
    setRect(first!.children[0]!, new DOMRect(100, 100, 188, 28));
    setRect(second!.children[0]!, new DOMRect(312, 100, 188, 56));
    const [one, two] = [...surface().querySelectorAll("li")];
    const nested = one!.contains(two!);
    setRect(one!, new DOMRect(332, 100, 168, nested ? 56 : 28));
    setRect(one!.querySelector("p")!, new DOMRect(332, 100, 168, 28));
    if (nested) setRect(two!.parentElement!, new DOMRect(364, 128, 136, 28));
    setRect(two!, new DOMRect(nested ? 364 : 332, 128, nested ? 136 : 168, 28));
    setRect(two!.querySelector("p")!, new DOMRect(nested ? 364 : 332, 128, nested ? 136 : 168, 28));
    return onChange;
  }

  // R-CHR-5: "落点的层级由横向移动决定", in a column as on the page.
  it("indents a list item inside a column by its grip, adding no column", async () => {
    const onChange = await listInColumn("- one\n- two");
    fireEvent.mouseMove(surface(), { clientX: 400, clientY: 142 });
    drag(await screen.findByRole("button", { name: /^Select/ }), [299, 142], [316, 130]);
    await waitFor(() => expect(onChange.mock.lastCall?.[0]).toBe(rowOf("left", "- one\n  - two")));
  });

  it("brings a nested task inside a column out by its box, adding no column", async () => {
    const onChange = await listInColumn("- [ ] one\n  - [ ] two");
    drag(surface().querySelectorAll("li > label")[1]!, [352, 142], [334, 130]);
    await waitFor(() => expect(onChange.mock.lastCall?.[0]).toBe(rowOf("left", "- [ ] one\n- [ ] two")));
  });

  // R-CHR-5: paragraphs move into a quote; a drag to its foot from the start side still means that.
  it("moves a paragraph into a quote at its foot, not into a column beside it", async () => {
    renderEditor("> quoted\n\nMoved");
    await waitFor(() => expect(surface().querySelectorAll("blockquote")).toHaveLength(1));
    place([...surface().children]);
    setRect(surface().children[0]!, new DOMRect(100, 100, 400, 28));
    setRect(surface().querySelector("blockquote > p")!, new DOMRect(120, 100, 380, 28));
    setRect(surface().children[1]!, new DOMRect(100, 140, 400, 28));
    fireEvent.mouseMove(surface(), { clientX: 300, clientY: 154 });
    drag(await screen.findByRole("button", { name: "Select block" }), [60, 154], [125, 124]);
    expect(surface().querySelector(".lx-md-column")).toBeNull();
    expect(surface().editor.state.doc.child(0).textContent).toBe("quotedMoved");
  });
});
