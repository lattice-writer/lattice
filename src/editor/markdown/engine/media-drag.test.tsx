/**
 * Pictures side by side, built and taken apart as a reader does it.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { LatticeVisualMarkdownEditor } from "./lattice-visual-editor";

vi.mock("@tauri-apps/api/core", async (importOriginal) => ({ ...(await importOriginal<typeof import("@tauri-apps/api/core")>()), invoke: vi.fn() }));

const surface = () => screen.getByRole("textbox", { name: "Markdown document editor" });
const setRect = (element: Element, rect: DOMRect) => vi.spyOn(element, "getBoundingClientRect").mockReturnValue(rect);

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

function renderEditor(text: string) {
  const onChange = vi.fn((_markdown: string, _previous: string) => true);
  render(<LatticeVisualMarkdownEditor text={text} activePath="notes.md" onChangeMarkdown={onChange} onUndo={() => true} onRedo={() => true} />);
  return onChange;
}

/** The pictures as drawn: blocks 100px tall, 20 apart, from 100 down; a row's items share its width. */
async function place(count: number) {
  await waitFor(() => expect(surface().querySelectorAll(".lx-md-image-frame")).toHaveLength(count));
  setRect(surface(), new DOMRect(100, 80, 400, 600));
  [...surface().children].forEach((block, index) => {
    const box = new DOMRect(100, 100 + index * 120, 400, 100);
    setRect(block, box);
    const row = block.querySelector(".lx-md-row");
    if (!row) {
      const picture = block.querySelector(".lx-md-image-frame");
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

function drag(from: Element, x: number, y: number) {
  fireEvent.pointerDown(from, { button: 0, clientX: 300, clientY: 0 });
  fireEvent.pointerMove(window, { clientX: x, clientY: y, buttons: 1 });
  fireEvent.pointerUp(window, { clientX: x, clientY: y });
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
    drag(screen.getAllByLabelText("Move this picture")[2]!, 110, 150);
    expect(await written(onChange, 1)).toBe(rowOf(["c", 16], ["a", 50], ["b", 30]));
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
});
