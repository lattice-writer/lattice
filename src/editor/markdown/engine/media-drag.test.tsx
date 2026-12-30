/**
 * Pictures side by side, built and taken apart as a reader does it.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { Editor } from "@tiptap/core";
import { afterEach, describe, expect, it, vi } from "vitest";
import { LatticeVisualMarkdownEditor } from "./lattice-visual-editor";

vi.mock("@tauri-apps/api/core", async (importOriginal) => ({ ...(await importOriginal<typeof import("@tauri-apps/api/core")>()), invoke: vi.fn() }));

const surface = () => screen.getByRole("textbox", { name: "Markdown document editor" });
const setRect = (element: Element, rect: DOMRect) => vi.spyOn(element, "getBoundingClientRect").mockReturnValue(rect);

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

function renderEditor(text: string, onLoadAsset?: (path: string) => Promise<string | null>) {
  const onChange = vi.fn((_markdown: string, _previous: string) => true);
  render(<LatticeVisualMarkdownEditor text={text} activePath="notes.md" onLoadAsset={onLoadAsset} onChangeMarkdown={onChange} onUndo={() => true} onRedo={() => true} />);
  return onChange;
}

/** The pictures as drawn: blocks 100px tall, 20 apart, from 100 down; a row's items share its width. */
async function place(count: number) {
  await waitFor(() => expect(surface().querySelectorAll(".lx-md-image-frame, .lx-md-iframe")).toHaveLength(count));
  setRect(surface(), new DOMRect(100, 80, 400, 600));
  [...surface().children].forEach((block, index) => {
    const box = new DOMRect(100, 100 + index * 120, 400, 100);
    setRect(block, box);
    const row = block.querySelector(".lx-md-row");
    if (!row) {
      const picture = block.querySelector(".lx-md-image-frame, .lx-md-iframe");
      if (picture) setRect(picture, box);
      return;
    }
    setRect(row, box);
    const items = [...row.querySelectorAll(":scope > .lx-md-row-item")];
    items.forEach((item, at) => setRect(item, new DOMRect(100 + (at * 400) / items.length, box.y, 400 / items.length, 100)));
  });
}

/** The drawn picture whose alt text or missing-file name is `name`. */
function picture(name: string): Element {
  const found = [...surface().querySelectorAll(".lx-md-image-frame")].find((frame) => frame.querySelector(`img[alt="${name}"], [aria-label="${name}"]`));
  if (!found) throw new Error(`${name} is not drawn`);
  return found;
}

function drag(from: Element, x: number, y: number, altKey = false) {
  fireEvent.pointerDown(from, { button: 0, clientX: 300, clientY: 0 });
  fireEvent.pointerMove(window, { clientX: x, clientY: y, buttons: 1, altKey });
  fireEvent.pointerUp(window, { clientX: x, clientY: y, altKey });
}

const written = async (onChange: ReturnType<typeof renderEditor>, times: number) => {
  await waitFor(() => expect(onChange).toHaveBeenCalledTimes(times));
  return onChange.mock.lastCall![0];
};

const tag = (name: string, width: number) => `<img src="${name}.png" alt="${name}" width="${width}%" />`;
const rowOf = (...items: [string, number][]) => items.map(([name, width]) => tag(name, width)).join(" ");

describe("pictures side by side", () => {
  // The brief: "拖到另一张图片或 iframe 的左右边…松手后并排成一排，最多 4 个" and the captain's "三个、四个并排和两个同样完整".
  it("join one, two and three others, each drop one change", async () => {
    const onChange = renderEditor("![a](a.png)\n\n![b](b.png)\n\n![c](c.png)\n\n![d](d.png)\n\n![e](e.png)");
    await place(5);
    drag(picture("b"), 495, 150);
    expect(await written(onChange, 1)).toBe(`${rowOf(["a", 49], ["b", 49])}\n\n![c](c.png)\n\n![d](d.png)\n\n![e](e.png)`);
    await place(5);
    drag(picture("c"), 105, 150);
    expect(await written(onChange, 2)).toBe(`${rowOf(["c", 32], ["a", 32], ["b", 32])}\n\n![d](d.png)\n\n![e](e.png)`);
    await place(5);
    drag(picture("d"), 495, 150);
    expect(await written(onChange, 3)).toBe(`${rowOf(["c", 24], ["a", 24], ["b", 23], ["d", 23])}\n\n![e](e.png)`);
    // A fifth does not fit: the drag means a place between blocks.
    await place(5);
    fireEvent.pointerDown(picture("e"), { button: 0, clientX: 300, clientY: 0 });
    fireEvent.pointerMove(window, { clientX: 495, clientY: 150, buttons: 1 });
    expect(document.querySelector(".lx-md-drop-line.is-side")).toBeNull();
    fireEvent.keyDown(window, { key: "Escape" });
  });

  // "每个都能单独拖到排内别的位置、别的排或单独一行".
  it("moves one within its row by its own grip, widths along with it", async () => {
    const onChange = renderEditor(rowOf(["a", 50], ["b", 30], ["c", 16]));
    await place(3);
    // Its own place, and the near half of its neighbour that faces it: the reviewed plan's drop that changes nothing.
    drag(screen.getAllByLabelText("Move this picture")[2]!, 440, 150);
    drag(screen.getAllByLabelText("Move this picture")[2]!, 340, 150);
    expect(surface().querySelectorAll(".lx-md-row-item")).toHaveLength(3);
    drag(screen.getAllByLabelText("Move this picture")[2]!, 110, 150);
    expect(await written(onChange, 1)).toBe(rowOf(["c", 16], ["a", 50], ["b", 30]));
    // Rightwards, where taking the item out first shifts the place it is put.
    await place(3);
    drag(screen.getAllByLabelText("Move this picture")[0]!, 380, 150);
    expect(await written(onChange, 2)).toBe(rowOf(["a", 50], ["c", 16], ["b", 30]));
  });

  // "把最右边那个拖到别处，剩下两个仍并排"; "拖出一排的图恢复原来大小".
  it("takes one out to stand alone and evens the rest, then ends the row", async () => {
    const onChange = renderEditor(`${rowOf(["a", 32], ["b", 32], ["c", 32])}\n\nText`);
    await place(3);
    drag(picture("c"), 300, 300);
    expect(await written(onChange, 1)).toBe(`${rowOf(["a", 49], ["b", 49])}\n\nText\n\n![c](c.png)`);
    await place(3);
    drag(picture("b"), 300, 500);
    expect(await written(onChange, 2)).toBe("![a](a.png)\n\nText\n\n![c](c.png)\n\n![b](b.png)");
  });

  // R-CHR-5: "With ⌥ (Alt) held when a drag is let go, the blocks stay and a copy lands at the drop line."
  it("copies beside itself, within its row and out of it, up to four", async () => {
    const onChange = renderEditor("![a](a.png)\n\nText");
    await place(1);
    drag(picture("a"), 495, 150, true);
    expect(await written(onChange, 1)).toBe(`${rowOf(["a", 49], ["a", 49])}\n\nText`);
    await place(2);
    drag(screen.getAllByLabelText("Move this picture")[0]!, 495, 150, true);
    expect(await written(onChange, 2)).toBe(`${rowOf(["a", 32], ["a", 32], ["a", 32])}\n\nText`);
    await place(3);
    drag(screen.getAllByLabelText("Move this picture")[0]!, 300, 300, true);
    expect(await written(onChange, 3)).toBe(`${rowOf(["a", 32], ["a", 32], ["a", 32])}\n\nText\n\n![a](a.png)`);
    // The lone copy joins by another copy, and the row is then full.
    await place(4);
    const lone = () => [...surface().querySelectorAll(".lx-md-image-frame")].at(-1)!;
    drag(lone(), 495, 150, true);
    const four = `${rowOf(["a", 24], ["a", 24], ["a", 23], ["a", 23])}\n\nText\n\n![a](a.png)`;
    expect(await written(onChange, 4)).toBe(four);
    await place(5);
    fireEvent.pointerDown(lone(), { button: 0, clientX: 300, clientY: 0 });
    fireEvent.pointerMove(window, { clientX: 495, clientY: 150, buttons: 1, altKey: true });
    expect(document.querySelector(".lx-md-drop-line.is-side")).toBeNull();
    fireEvent.keyDown(window, { key: "Escape" });
    // Nor does the full row take a copy of one of its own.
    fireEvent.pointerDown(screen.getAllByLabelText("Move this picture")[0]!, { button: 0, clientX: 300, clientY: 0 });
    fireEvent.pointerMove(window, { clientX: 495, clientY: 150, buttons: 1, altKey: true });
    expect(document.querySelector(".lx-md-drop-line.is-side")).toBeNull();
    fireEvent.keyDown(window, { key: "Escape" });
  });

  // "拖到另一张图片或 iframe 的左右边": a file that opens on a row has the caret resting in the row's source, and the
  // browser focuses the editor at the press.
  it("keeps the row a file opens on drawn while a picture below is pressed and dragged to it", async () => {
    const onChange = renderEditor(`${rowOf(["a", 49], ["b", 49])}\n\n![c](c.png)`);
    await place(3);
    fireEvent.pointerDown(picture("c"), { button: 0, clientX: 300, clientY: 0 });
    act(() => surface().focus());
    expect(surface().querySelectorAll(".lx-md-row-item")).toHaveLength(2);
    fireEvent.pointerMove(window, { clientX: 495, clientY: 150, buttons: 1 });
    fireEvent.pointerUp(window, { clientX: 495, clientY: 150 });
    expect(await written(onChange, 1)).toBe(rowOf(["a", 32], ["b", 32], ["c", 32]));
  });

  // The approved plan: the picture left of a row "变回单张，还能拖". Edited in source, it stays HTML until the file is read again.
  it("joins a picture to the one left after a row's source is edited down to it, level with its shape", async () => {
    // A row reads a project file through the host, and draws a placeholder with no shape when there is none.
    const onChange = renderEditor(`${rowOf(["a", 49], ["b", 49])}\n\n![c](c.png)`, async () => "data:image/png;base64,iVBORw0KGgo=");
    await place(3);
    const { editor } = surface() as HTMLElement & { editor: Editor };
    act(() => void editor.commands.deleteRange({ from: 1 + tag("a", 49).length, to: 1 + rowOf(["a", 49], ["b", 49]).length }));
    expect(await written(onChange, 1)).toBe(`${tag("a", 49)}\n\n![c](c.png)`);
    await place(2);
    const shape = async (name: string, width: number) => {
      const image = await waitFor(() => {
        const found = picture(name).querySelector("img");
        expect(found).not.toBeNull();
        return found!;
      });
      Object.defineProperties(image, { naturalWidth: { value: width }, naturalHeight: { value: 100 } });
    };
    await shape("a", 100);
    await shape("c", 200);
    drag(picture("c"), 495, 150);
    // 98% of the line, one third and two thirds.
    expect(await written(onChange, 2)).toBe(rowOf(["a", 33], ["c", 65]));
  });

  // The captain's choice: "可以并排，显示时从网络加载，和单张一样" - also for the one left of an edited row.
  it("keeps drawing the network picture left of an edited row", async () => {
    const two = '<img src="https://example.com/a.png" alt="a" width="49%" />';
    renderEditor(`${two} <img src="https://example.com/b.png" alt="b" width="49%" />`);
    await place(2);
    const { editor } = surface() as HTMLElement & { editor: Editor };
    act(() => void editor.commands.deleteRange({ from: 1 + two.length, to: editor.state.doc.firstChild!.nodeSize - 1 }));
    await waitFor(() => expect([...surface().querySelectorAll("img")].map((image) => image.getAttribute("src"))).toEqual(["https://example.com/a.png"]));
  });

  // R-BLK-3: a picture with no width of its own is drawn at its own size, not across the line.
  it("draws the one picture left without a width at its own size", async () => {
    const two = tag("a", 49);
    renderEditor(rowOf(["a", 49], ["b", 49]));
    await place(2);
    const { editor } = surface() as HTMLElement & { editor: Editor };
    act(() => void editor.commands.deleteRange({ from: 1 + two.length, to: editor.state.doc.firstChild!.nodeSize - 1 }));
    const width = ' width="49%"';
    act(() => void editor.commands.deleteRange({ from: 1 + two.indexOf(width), to: 1 + two.indexOf(width) + width.length }));
    await waitFor(() => expect(surface().querySelector(".lx-md-lone-picture .lx-md-image")?.getAttribute("data-image-size")).toBe("auto"));
    expect(surface().querySelector(".lx-md-lone-picture[data-sized]")).toBeNull();
  });

  // "拖动细条只改左右两个的宽度…双击回到一样高".
  it("shares the line between the two beside the dragged bar, and evens them on a double click", async () => {
    const onChange = renderEditor(rowOf(["a", 32], ["b", 32], ["c", 32]));
    await place(3);
    const bar = screen.getAllByRole("separator", { name: "Resize the two beside this line" })[1]!;
    bar.setPointerCapture = () => {};
    fireEvent.pointerDown(bar, { button: 0, clientX: 300, clientY: 150 });
    // 40px of the 400px line is 10%.
    fireEvent.pointerMove(window, { clientX: 340, clientY: 150, buttons: 1 });
    expect([...surface().querySelectorAll(".lx-md-row-share")].map((label) => label.textContent)).toEqual(["42%", "22%"]);
    fireEvent.pointerUp(window, { clientX: 340, clientY: 150 });
    expect(await written(onChange, 1)).toBe(rowOf(["a", 32], ["b", 42], ["c", 22]));
    fireEvent.doubleClick(screen.getAllByRole("separator")[1]!);
    expect(await written(onChange, 2)).toBe(rowOf(["a", 32], ["b", 32], ["c", 32]));
  });

  // The ask for embedded pages: they are only ever scaled whole, never across alone, in a row too.
  it("scales the page beside a dragged bar with its share, and lets it fit itself on a double click", async () => {
    // jsdom lays nothing out: the page's share of the 400 px line.
    vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(196);
    const onChange = renderEditor(`<iframe src="p.html" width="49%" height="140"></iframe> ${tag("a", 49)}`);
    await place(2);
    const bar = () => screen.getByRole("separator", { name: "Resize the two beside this line" });
    fireEvent.pointerDown(bar(), { button: 0, clientX: 300, clientY: 150 });
    fireEvent.pointerMove(window, { clientX: 340, clientY: 150, buttons: 1 });
    fireEvent.pointerUp(window, { clientX: 340, clientY: 150 });
    expect(await written(onChange, 1)).toBe(`<iframe src="p.html" width="59%" height="140" data-page-width="196"></iframe> ${tag("a", 39)}`);
    fireEvent.doubleClick(bar());
    expect(await written(onChange, 2)).toBe(`<iframe src="p.html" width="49%" height="140"></iframe> ${tag("a", 49)}`);
  });

  // The brief: "把图片或 HTML iframe 拖到另一张图片或 iframe 的左右边"; a page keeps its height and its other bytes.
  it("joins a page to a picture and another page to that one, one change a drop", async () => {
    const onChange = renderEditor('<iframe src="p.html" width="640" height="140"></iframe>\n\n![a](a.png)\n\n<iframe title="q" src="q.html" height="200"></iframe>');
    const label = (index: number) => surface().querySelectorAll(".lx-md-raw-label")[index]!;
    await place(3);
    drag(label(0), 105, 270);
    const pair = '<iframe src="p.html" width="49%" height="140"></iframe> <img src="a.png" alt="a" width="49%" />';
    expect(await written(onChange, 1)).toBe(`${pair}\n\n<iframe title="q" src="q.html" height="200"></iframe>`);
    await place(3);
    drag(label(0), 105, 150);
    expect(await written(onChange, 2)).toBe('<iframe title="q" src="q.html" height="200" width="32%"></iframe> <iframe src="p.html" width="32%" height="140"></iframe> <img src="a.png" alt="a" width="32%" />');
  });

  // The approved plan: each drag of a line is one undo step.
  it("publishes a finished gesture at once, not with the next", async () => {
    const onChange = renderEditor(rowOf(["a", 50], ["b", 30], ["c", 16]));
    await place(3);
    fireEvent.doubleClick(screen.getAllByRole("separator")[0]!);
    expect(onChange).toHaveBeenCalledTimes(1);
    expect(onChange.mock.lastCall![0]).toBe(rowOf(["a", 40], ["b", 40], ["c", 16]));
  });

  // A list item's box and grip move the item, so its check cannot be lost to a row.
  it("moves a checked task by its box as a task, even beside a picture", async () => {
    const onChange = renderEditor("- [x] ![a](a.png)\n\n![b](b.png)");
    await place(2);
    drag(surface().querySelector("li[data-type=taskItem] > label")!, 300, 300);
    expect(await written(onChange, 1)).toBe("![b](b.png)\n\n- [x] ![a](a.png)");
  });

  // LATT-970: "把任何一块…拖到另一块的左右边，就左右分栏": at a picture's edge the item stands beside it, check and all.
  it("stands a checked task beside a picture as a task", async () => {
    const onChange = renderEditor("- [x] ![a](a.png)\n\n![b](b.png)");
    await place(2);
    drag(surface().querySelector("li[data-type=taskItem] > label")!, 495, 300);
    const cell = (body: string) => `<td valign="top" width="49%">\n\n${body}\n\n</td>`;
    expect(await written(onChange, 1)).toBe(`<table><tr>\n${cell("![b](b.png)")}\n${cell("- [x] ![a](a.png)")}\n</tr></table>`);
  });

  // Positions held by a drag name other things once the document changes under it.
  it("gives a drag up when the file changes under it", async () => {
    const onChange = vi.fn((_markdown: string, _previous: string) => true);
    const editor = (text: string) => <LatticeVisualMarkdownEditor text={text} activePath="notes.md" onChangeMarkdown={onChange} onUndo={() => true} onRedo={() => true} />;
    const { rerender } = render(editor(rowOf(["a", 49], ["b", 49])));
    await place(2);
    fireEvent.pointerDown(screen.getAllByLabelText("Move this picture")[1]!, { button: 0, clientX: 300, clientY: 0 });
    fireEvent.pointerMove(window, { clientX: 300, clientY: 400, buttons: 1 });
    rerender(editor(rowOf(["b", 49], ["a", 49])));
    await waitFor(() => expect(surface().querySelector(".lx-md-row-item")?.contains(picture("b"))).toBe(true));
    fireEvent.pointerUp(window, { clientX: 300, clientY: 400 });
    expect(surface().querySelectorAll(".lx-md-row-item")).toHaveLength(2);
    expect(onChange).not.toHaveBeenCalled();
  });

  // The approved plan: "图片照画" with text between, and "剩下的那张变回单张，还能拖".
  it("draws pictures whose row was broken by hand, and joins one again", async () => {
    const onChange = renderEditor('see <img src="a.png" alt="a" width="49%" /> and <img src="c.png" alt="c" width="49%" />\n\n<img src="b.png" alt="b" width="49%" />\n\n![d](d.png)');
    await place(4);
    drag(picture("b"), 495, 390);
    expect(await written(onChange, 1)).toBe(`see <img src="a.png" alt="a" width="49%" /> and <img src="c.png" alt="c" width="49%" />\n\n${rowOf(["d", 49], ["b", 49])}`);
  });

  // The captain's choice: "可以并排，显示时从网络加载，和单张一样".
  it("joins pictures from the network and loads them as pictures alone do", async () => {
    const onChange = renderEditor("![a](https://example.com/a.png)\n\n![b](//example.com/b.png)");
    await place(2);
    drag(picture("b"), 495, 150);
    expect(await written(onChange, 1)).toBe('<img src="https://example.com/a.png" alt="a" width="49%" /> <img src="//example.com/b.png" alt="b" width="49%" />');
    await waitFor(() => expect([...surface().querySelectorAll(".lx-md-row img")].map((image) => image.getAttribute("src"))).toEqual(["https://example.com/a.png", "//example.com/b.png"]));
  });

  // Only a network address written as one reaches a browser; anything else it would resolve itself does not.
  it("loads nothing from a source in disguise or a path out of the project", async () => {
    // A browser strips the control character and resolves the rest; a path out of the project is no file of it.
    renderEditor('<img src="&#1;https://example.com/%zz.png" alt="a" width="49%" /> <img src="../../b.png" alt="b" width="49%" />\n\nsee <img src="../../c.png" alt="c" width="49%" />');
    await place(3);
    expect(surface().querySelector("img[src]")).toBeNull();
  });

  // R-BLK-16: a block's source is one button away, a row of pictures included.
  it("keeps the source button for a row of pictures", async () => {
    renderEditor(rowOf(["a", 49], ["b", 49]));
    await place(2);
    expect(screen.getByRole("button", { name: "Edit HTML" })).toBeTruthy();
  });
});
