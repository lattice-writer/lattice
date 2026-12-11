import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { TextSelection } from "@tiptap/pm/state";
import type { Editor } from "@tiptap/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { VisualMarkdownEditorProps } from "../visual-editor-props";
import { LatticeVisualMarkdownEditor } from "./lattice-visual-editor";
import type { ListFold, ListFolds } from "./list-folds";
import { listZoomKey } from "./list-zoom";

// Rules: the captain's "我希望列表可以收起来和展开, 我希望用类似思维导图式的写列表是丝滑且让人享受的" and LATT-265's
// outline-zoom part: ⌘] zooms into an item (a leaf too), ⌘[ out one level, breadcrumbs, a title that stays editable,
// Enter at its end makes a first child, find keeps to the zoom, a jump outside leaves it, the zoom is the host's to keep.

type Props = VisualMarkdownEditorProps;
const surface = () => screen.getByRole("textbox", { name: "Markdown document editor" }) as HTMLElement & { editor: Editor };

/** The hash of no ancestors, as list-fold-model.ts writes it for a top-level item (FNV-1a of the empty string). */
const ROOT = "811c9dc5";

function renderEditor(text: string, options: { zoom?: ListFold | null; folds?: ListFold[]; zoomable?: boolean } = {}) {
  const onChange = vi.fn<Props["onChangeMarkdown"]>(() => true);
  const onFolds = vi.fn<ListFolds["onChange"]>();
  const onZoom = vi.fn<NonNullable<ListFolds["onZoom"]>>();
  const listFolds: ListFolds = {
    folds: options.folds ?? [], onChange: onFolds, zoom: options.zoom ?? null, fileName: "notes.md",
    ...(options.zoomable === false ? {} : { onZoom }),
  };
  render(<LatticeVisualMarkdownEditor text={text} activePath="notes.md" onChangeMarkdown={onChange} onUndo={() => true} onRedo={() => true} listFolds={listFolds} editable />);
  return { onChange, onFolds, onZoom, get editor() { return surface().editor; } };
}

function textEnd(editor: Editor, text: string) {
  let found = -1;
  editor.state.doc.descendants((node, pos) => {
    if (found < 0 && node.isText && node.text === text) found = pos + text.length;
    return found < 0;
  });
  return found;
}
function caret(editor: Editor, pos: number) {
  act(() => {
    editor.view.focus();
    editor.view.dispatch(editor.state.tr.setSelection(TextSelection.create(editor.state.doc, pos)));
  });
}
/** Press ⌘ plus a key; jsdom is not a Mac, so the engine's Mod is Control. Returns whether the page left the press alone. */
function press(name: string, keyCode: number) {
  let left = false;
  act(() => { left = fireEvent.keyDown(surface(), { key: name, keyCode, ctrlKey: true }); });
  return left;
}
const zoomIn = () => press("]", 221);
const zoomOut = () => press("[", 219);
const key = (name: string) => act(() => { fireEvent.keyDown(surface(), { key: name }); });
const item = (text: string) => Array.from(surface().querySelectorAll("li")).find((li) => li.querySelector(":scope > p")?.textContent === text) as HTMLElement;
const zoomed = () => listZoomKey.getState(surface().editor.state)?.zoomed ?? null;
const DOC = "- a\n  - a1\n    - x\n  - a2\n- b\n  - b1\n- c\n";

afterEach(() => cleanup());

describe("list zoom", () => {
  it("does nothing where the host gave no onZoom", async () => {
    const { editor, onZoom } = renderEditor(DOC, { zoomable: false });
    await waitFor(() => expect(item("a")).toBeTruthy());
    caret(editor, textEnd(editor, "a"));
    const left = zoomIn();
    expect(left).toBe(true);
    expect(surface().querySelector(".lx-zoom-root")).toBeNull();
    expect(onZoom).not.toHaveBeenCalled();
  });

  it("zoom into the item at the caret on ⌘], showing only its subtree, and tell the host by name without editing the file", async () => {
    const { editor, onZoom, onChange } = renderEditor(DOC);
    await waitFor(() => expect(item("a")).toBeTruthy());
    caret(editor, textEnd(editor, "a1"));
    const left = zoomIn();
    expect(left).toBe(false);
    await waitFor(() => expect(item("a1").classList.contains("lx-zoom-root")).toBe(true));
    expect(item("a").classList.contains("lx-zoom-path")).toBe(true);
    expect(item("a2").classList.contains("lx-zoom-hidden")).toBe(true);
    expect(item("b").classList.contains("lx-zoom-hidden")).toBe(true);
    expect(item("c").classList.contains("lx-zoom-hidden")).toBe(true);
    expect(item("a1").querySelector(":scope > p")?.classList.contains("lx-zoom-title")).toBe(true);
    expect(item("x").classList.contains("lx-zoom-hidden")).toBe(false);
    expect(onZoom).toHaveBeenLastCalledWith({ text: "a1", ancestors: expect.stringMatching(/^[0-9a-f]{8}$/), n: 0 });
    expect(onChange).not.toHaveBeenCalled();
  });

  it("zoom into an item with nothing nested", async () => {
    const { editor } = renderEditor(DOC);
    await waitFor(() => expect(item("c")).toBeTruthy());
    caret(editor, textEnd(editor, "c"));
    zoomIn();
    await waitFor(() => expect(item("c").classList.contains("lx-zoom-root")).toBe(true));
    expect(item("a").classList.contains("lx-zoom-hidden")).toBe(true);
  });

  it("zoom out one level on ⌘[, to the item it was in and then to the whole file, and leave ⌘[ to the app when not zoomed", async () => {
    const { editor, onZoom } = renderEditor(DOC);
    await waitFor(() => expect(item("a")).toBeTruthy());
    expect(zoomOut()).toBe(true);
    caret(editor, textEnd(editor, "x"));
    zoomIn();
    await waitFor(() => expect(item("x").classList.contains("lx-zoom-root")).toBe(true));
    expect(zoomOut()).toBe(false);
    await waitFor(() => expect(item("a1").classList.contains("lx-zoom-root")).toBe(true));
    zoomOut();
    await waitFor(() => expect(item("a").classList.contains("lx-zoom-root")).toBe(true));
    zoomOut();
    await waitFor(() => expect(surface().querySelector(".lx-zoom-root")).toBeNull());
    expect(surface().querySelector(".lx-zoom-hidden")).toBeNull();
    expect(onZoom).toHaveBeenLastCalledWith(null);
    expect(zoomOut()).toBe(true);
  });

  it("open a folded item when zooming into it", async () => {
    const { editor } = renderEditor(DOC, { folds: [{ text: "a", ancestors: ROOT, n: 0 }] });
    await waitFor(() => expect(item("a").getAttribute("data-lx-fold")).toBe("folded"));
    caret(editor, textEnd(editor, "a"));
    zoomIn();
    await waitFor(() => expect(item("a").getAttribute("data-lx-fold")).toBe("open"));
    expect(item("a").classList.contains("lx-zoom-root")).toBe(true);
  });

  it("draw breadcrumbs of the file and the items it is in, and step out by pressing one", async () => {
    const { editor } = renderEditor(DOC);
    await waitFor(() => expect(item("a")).toBeTruthy());
    caret(editor, textEnd(editor, "x"));
    zoomIn();
    const crumbs = () => document.querySelector(".lx-md-zoom-crumbs") as HTMLElement;
    await waitFor(() => expect(crumbs()?.hidden).toBe(false));
    expect(Array.from(crumbs().querySelectorAll(".lx-md-zoom-crumb")).map((crumb) => crumb.textContent)).toEqual(["notes.md", "a", "a1", "x"]);
    expect(crumbs().querySelector("[aria-current]")?.textContent).toBe("x");
    fireEvent.click(Array.from(crumbs().querySelectorAll("button")).find((button) => button.textContent === "a")!);
    await waitFor(() => expect(item("a").classList.contains("lx-zoom-root")).toBe(true));
    fireEvent.click(crumbs().querySelector("button")!);
    await waitFor(() => expect(surface().querySelector(".lx-zoom-root")).toBeNull());
    expect(crumbs().hidden).toBe(true);
  });

  it("mark the editor's frame while zoomed, so the heading rail goes", async () => {
    const { editor } = renderEditor(DOC);
    await waitFor(() => expect(item("a")).toBeTruthy());
    const frame = surface().closest(".lx-md-editor")!;
    expect(frame.hasAttribute("data-list-zoomed")).toBe(false);
    caret(editor, textEnd(editor, "b"));
    zoomIn();
    await waitFor(() => expect(frame.hasAttribute("data-list-zoomed")).toBe(true));
  });

  it("make a first child on Enter at the end of the title, whether or not the item has children", async () => {
    const { editor, onChange } = renderEditor(DOC);
    await waitFor(() => expect(item("a")).toBeTruthy());
    caret(editor, textEnd(editor, "c"));
    zoomIn();
    await waitFor(() => expect(item("c").classList.contains("lx-zoom-root")).toBe(true));
    key("Enter");
    await waitFor(() => expect(onChange).toHaveBeenCalled());
    expect(String(onChange.mock.lastCall?.[0])).toBe("- a\n  - a1\n    - x\n  - a2\n- b\n  - b1\n- c\n  -\n");
    expect(zoomed()).not.toBeNull();
    expect(editor.state.selection.$from.parent.textContent).toBe("");
    expect(editor.state.selection.$from.depth).toBeGreaterThan(3);
  });

  it("keep the title where it is on Backspace at its start and Tab", async () => {
    const { editor, onChange } = renderEditor(DOC);
    await waitFor(() => expect(item("b")).toBeTruthy());
    caret(editor, textEnd(editor, "b") - 1);
    zoomIn();
    await waitFor(() => expect(item("b").classList.contains("lx-zoom-root")).toBe(true));
    key("Backspace");
    key("Tab");
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(onChange).not.toHaveBeenCalled();
    expect(zoomed()).not.toBeNull();
  });

  it("leave the zoom for the nearest item left when the zoomed one is deleted", async () => {
    const { editor } = renderEditor(DOC);
    await waitFor(() => expect(item("a1")).toBeTruthy());
    caret(editor, textEnd(editor, "a1"));
    zoomIn();
    await waitFor(() => expect(item("a1").classList.contains("lx-zoom-root")).toBe(true));
    const a1 = item("a1");
    const from = editor.view.posAtDOM(a1, 0) - 1;
    act(() => { editor.view.dispatch(editor.state.tr.delete(from, from + editor.state.doc.nodeAt(from)!.nodeSize)); });
    await waitFor(() => expect(item("a").classList.contains("lx-zoom-root")).toBe(true));
  });

  it("leave the zoom when a jump puts the caret outside it", async () => {
    const { editor, onChange } = renderEditor(DOC);
    await waitFor(() => expect(item("a")).toBeTruthy());
    caret(editor, textEnd(editor, "a"));
    zoomIn();
    await waitFor(() => expect(item("a").classList.contains("lx-zoom-root")).toBe(true));
    caret(editor, textEnd(editor, "b1"));
    await waitFor(() => expect(surface().querySelector(".lx-zoom-root")).toBeNull());
    expect(onChange).not.toHaveBeenCalled();
  });

  it("zoom again into the item the host kept when the file opens", async () => {
    renderEditor(DOC, { zoom: { text: "b", ancestors: ROOT, n: 0 } });
    await waitFor(() => expect(item("b").classList.contains("lx-zoom-root")).toBe(true));
    expect(item("a").classList.contains("lx-zoom-hidden")).toBe(true);
    expect(surface().editor.state.selection.$from.parent.textContent).toBe("b");
  });

  it("drop a kept zoom whose item is no longer there", async () => {
    renderEditor(DOC, { zoom: { text: "gone", ancestors: ROOT, n: 0 } });
    await waitFor(() => expect(item("a")).toBeTruthy());
    expect(surface().querySelector(".lx-zoom-root")).toBeNull();
  });

  it("search only the zoomed item until asked for the whole file", async () => {
    const { editor } = renderEditor("- apple one\n  - apple two\n- apple three\n");
    await waitFor(() => expect(item("apple one")).toBeTruthy());
    caret(editor, textEnd(editor, "apple one"));
    zoomIn();
    await waitFor(() => expect(item("apple one").classList.contains("lx-zoom-root")).toBe(true));
    act(() => { fireEvent.keyDown(surface(), { key: "f", keyCode: 70, ctrlKey: true }); });
    const input = await screen.findByRole("searchbox");
    fireEvent.change(input, { target: { value: "apple" } });
    await waitFor(() => expect(screen.getByRole("status").textContent).toMatch(/ of 2$/));
    fireEvent.click(screen.getByRole("button", { name: "Search the whole file" }));
    await waitFor(() => expect(screen.getByRole("status").textContent).toMatch(/ of 3$/));
  });
});
