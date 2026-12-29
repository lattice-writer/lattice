/**
 * Blocks side by side, made by a drag as a reader does it.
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

const cell = (width: number, body: string) => `<td valign="top" width="${width}%">\n\n${body}\n\n</td>`;

describe("blocks side by side", () => {
  // LATT-970: "把任何一块…拖到另一块的左右边，就左右分栏" and "分隔条细长，从最高那一栏的顶到底".
  it("stands a picture beside a paragraph in one change, with a line between them", async () => {
    const onChange = vi.fn((_markdown: string, _previous: string) => true);
    render(<LatticeVisualMarkdownEditor text={"![a](a.png)\n\nRight text"} activePath="notes.md" onChangeMarkdown={onChange} onUndo={() => true} onRedo={() => true} />);
    await waitFor(() => expect(surface().querySelectorAll(".lx-md-image-frame")).toHaveLength(1));
    setRect(surface(), new DOMRect(100, 80, 400, 600));
    [...surface().children].forEach((block, index) => setRect(block, new DOMRect(100, 100 + index * 120, 400, 100)));
    const picture = surface().querySelector(".lx-md-image-frame")!;
    setRect(picture, new DOMRect(100, 100, 100, 100));

    fireEvent.pointerDown(picture, { button: 0, clientX: 150, clientY: 150 });
    fireEvent.pointerMove(window, { clientX: 495, clientY: 270, buttons: 1 });
    expect(document.querySelector(".lx-md-drop-line.is-side")).not.toBeNull();
    fireEvent.pointerUp(window, { clientX: 495, clientY: 270 });

    await waitFor(() => expect(onChange).toHaveBeenCalledTimes(1));
    expect(onChange.mock.lastCall![0]).toBe(`<table><tr>\n${cell(49, "Right text")}\n${cell(49, "![a](a.png)")}\n</tr></table>`);
    expect(screen.getAllByRole("separator", { name: "Resize the two beside this line" })).toHaveLength(1);
  });
});
