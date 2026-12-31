import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { TextSelection } from "@tiptap/pm/state";
import type { Editor } from "@tiptap/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { VisualMarkdownEditorProps } from "../visual-editor-props";
import { selectedBlocks } from "./block-selection";
import { LatticeVisualMarkdownEditor } from "./lattice-visual-editor";
import type { ListFold, ListFolds } from "./list-folds";
import { openMarkdown, semanticKey } from "./markdown-document";
import { joinIntoPrevious } from "./outline-keys";

// Rules: the captain's "我希望列表可以收起来和展开, 我希望用类似思维导图式的写列表是丝滑且让人享受的"
// (LATT-250's approved outline-fold part: folding, its keys, and the three outline keys that broke outlining).

type Props = VisualMarkdownEditorProps;
const surface = () => screen.getByRole("textbox", { name: "Markdown document editor" }) as HTMLElement & { editor: Editor };

/** The hash of no ancestors, as list-folds.ts writes it for a top-level item (FNV-1a of the empty string). */
const ROOT = "811c9dc5";

function renderEditor(text: string, folds: ListFold[] | null = [], editable = true) {
  const onChange = vi.fn<Props["onChangeMarkdown"]>(() => true);
  const onFolds = vi.fn<ListFolds["onChange"]>();
  const listFolds: ListFolds | undefined = folds ? { folds, onChange: onFolds } : undefined;
  render(<LatticeVisualMarkdownEditor text={text} activePath="notes.md" onChangeMarkdown={onChange} onUndo={() => true} onRedo={() => true} listFolds={listFolds} editable={editable} />);
  return { onChange, onFolds, get editor() { return surface().editor; } };
}

function textEnd(editor: Editor, text: string) {
  let found = -1;
  editor.state.doc.descendants((node, pos) => {
    if (found < 0 && node.isText && node.text === text) found = pos + text.length;
    return found < 0;
  });
  return found;
}
const textStart = (editor: Editor, text: string) => textEnd(editor, text) - text.length;
/** The caret position inside the first item whose text is empty. */
function emptyItemText(editor: Editor) {
  let found = -1;
  editor.state.doc.descendants((node, pos) => {
    if (found < 0 && node.type.name === "listItem" && node.textContent === "") found = pos + 2;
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
const key = (name: string, extra: Record<string, unknown> = {}) => act(() => { fireEvent.keyDown(surface(), { key: name, ...extra }); });
const move = (arrow: string) => key(arrow, { ctrlKey: true, shiftKey: true });
// A bullet press is a click only once the pointer is released where it went down (it drags the item otherwise).
const press = (element: Element) => {
  fireEvent.mouseDown(element);
  fireEvent.pointerUp(window);
};
const item = (text: string) => Array.from(surface().querySelectorAll("li")).find((li) => li.querySelector(":scope > p")?.textContent === text) as HTMLElement;
const markdownOf = (onChange: ReturnType<typeof vi.fn>) => String(onChange.mock.lastCall?.[0]);
const settle = () => act(async () => { await new Promise((resolve) => setTimeout(resolve, 700)); });
const DOC = "- a\n  - a1\n  - a2\n  - a3\n- b\n  - b1\n- c\n";

async function expectWritten(editor: Editor, onChange: ReturnType<typeof vi.fn>, markdown: string) {
  await waitFor(() => expect(markdownOf(onChange)).toBe(markdown));
  const reopened = openMarkdown(markdownOf(onChange), editor.schema);
  if ("unavailable" in reopened) throw new Error(reopened.unavailable);
  expect(semanticKey(reopened.doc.children)).toBe(semanticKey(editor.state.doc.children));
}

afterEach(() => cleanup());

describe("list folds", () => {
  it("leave a list as it was drawn when the host asks for none", async () => {
    const { editor, onChange } = renderEditor(DOC, null);
    await waitFor(() => expect(item("a")).toBeTruthy());
    expect(surface().querySelector("[data-lx-fold]")).toBeNull();
    caret(editor, textEnd(editor, "a"));
    key("Enter");
    await waitFor(() => expect(onChange).toHaveBeenCalled());
    expect(markdownOf(onChange)).toBe("- a\n- - a1\n  - a2\n  - a3\n- b\n  - b1\n- c\n");
  });

  it("fold an item with children on a press of its bullet, naming it and its count, without touching the text", async () => {
    const { onChange, onFolds } = renderEditor(DOC);
    await waitFor(() => expect(item("a")).toBeTruthy());
    expect(item("a").getAttribute("data-lx-fold")).toBe("open");
    expect(item("a").getAttribute("data-lx-fold-n")).toBe("3");
    press(item("a"));
    await waitFor(() => expect(item("a").getAttribute("data-lx-fold")).toBe("folded"));
    expect(item("a").getAttribute("aria-expanded")).toBe("false");
    expect(onFolds).toHaveBeenLastCalledWith([{ text: "a", ancestors: ROOT, n: 0 }]);
    await settle();
    expect(onChange).not.toHaveBeenCalled();
    press(item("a"));
    await waitFor(() => expect(item("a").getAttribute("data-lx-fold")).toBe("open"));
    expect(onFolds).toHaveBeenLastCalledWith([]);
  });

  it("drag an item by its bullet without folding it, and never select it", async () => {
    const { editor, onFolds } = renderEditor(DOC);
    await waitFor(() => expect(item("a")).toBeTruthy());
    const before = editor.state.selection.toJSON();
    fireEvent.mouseDown(item("a"), { clientX: 10, clientY: 10 });
    fireEvent.pointerMove(window, { clientX: 10, clientY: 60, buttons: 1 });
    fireEvent.pointerUp(window, { clientX: 10, clientY: 60 });
    await settle();
    expect(item("a").getAttribute("data-lx-fold")).toBe("open");
    expect(onFolds).not.toHaveBeenCalled();
    expect(editor.state.selection.toJSON()).toEqual(before);
    expect(document.querySelector(".lx-md-drag-ghost, .lx-md-drop-line")).toBeNull();
  });

  it("ignore a press on the bullet of an item with nothing nested", async () => {
    const { editor, onFolds } = renderEditor(DOC);
    await waitFor(() => expect(item("c")).toBeTruthy());
    expect(item("c").hasAttribute("data-lx-fold")).toBe(false);
    // jsdom has no elementFromPoint, which a press reads; the stub goes back as it was.
    const original = document.elementFromPoint;
    document.elementFromPoint = () => null;
    try {
      press(item("c"));
    } finally {
      document.elementFromPoint = original;
    }
    expect(onFolds).not.toHaveBeenCalled();
    expect(editor.state.doc.textContent).toContain("c");
  });

  it("fold the item at the caret on ⌘., or its parent from a leaf, and every item on ⌘⇧.", async () => {
    const { editor } = renderEditor(DOC);
    await waitFor(() => expect(item("a")).toBeTruthy());
    caret(editor, textEnd(editor, "a2"));
    key(".", { ctrlKey: true, keyCode: 190 });
    await waitFor(() => expect(item("a").getAttribute("data-lx-fold")).toBe("folded"));
    expect(item("b").getAttribute("data-lx-fold")).toBe("open");
    key(".", { ctrlKey: true, shiftKey: true, keyCode: 190 });
    await waitFor(() => expect(item("b").getAttribute("data-lx-fold")).toBe("folded"));
    key(".", { ctrlKey: true, shiftKey: true, keyCode: 190 });
    await waitFor(() => expect(item("a").getAttribute("data-lx-fold")).toBe("open"));
    expect(item("b").getAttribute("data-lx-fold")).toBe("open");
  });

  it("move a caret inside what folds to the end of that item's text", async () => {
    const { editor } = renderEditor(DOC);
    await waitFor(() => expect(item("a")).toBeTruthy());
    caret(editor, textEnd(editor, "a2"));
    press(item("a"));
    await waitFor(() => expect(item("a").getAttribute("data-lx-fold")).toBe("folded"));
    expect(editor.state.selection.head).toBe(textEnd(editor, "a"));
  });

  it("unfold the items that hide a caret something else lands in", async () => {
    const { editor } = renderEditor(DOC, [{ text: "a", ancestors: ROOT, n: 0 }]);
    await waitFor(() => expect(item("a").getAttribute("data-lx-fold")).toBe("folded"));
    caret(editor, textEnd(editor, "a2"));
    await waitFor(() => expect(item("a").getAttribute("data-lx-fold")).toBe("open"));
  });

  it("step over a folded subtree on the arrow keys", async () => {
    const { editor } = renderEditor(DOC, [{ text: "a", ancestors: ROOT, n: 0 }]);
    await waitFor(() => expect(item("a").getAttribute("data-lx-fold")).toBe("folded"));
    caret(editor, textEnd(editor, "a"));
    key("ArrowDown");
    expect(editor.state.selection.$head.parent.textContent).toBe("b");
    expect(item("a").getAttribute("data-lx-fold")).toBe("folded");
    key("ArrowUp");
    expect(editor.state.selection.$head.parent.textContent).toBe("a");
  });

  it("read the folds the host kept by signature and drop one no item matches", async () => {
    const { onFolds } = renderEditor(DOC, [{ text: "b", ancestors: ROOT, n: 0 }, { text: "gone", ancestors: ROOT, n: 0 }, { text: "b", ancestors: ROOT, n: 1 }]);
    await waitFor(() => expect(item("b").getAttribute("data-lx-fold")).toBe("folded"));
    expect(item("a").getAttribute("data-lx-fold")).toBe("open");
    press(item("a"));
    await waitFor(() => expect(item("a").getAttribute("data-lx-fold")).toBe("folded"));
    expect(onFolds).toHaveBeenLastCalledWith([{ text: "a", ancestors: ROOT, n: 0 }, { text: "b", ancestors: ROOT, n: 0 }]);
  });

  it("keep an item folded while its own text is typed", async () => {
    const { editor, onFolds } = renderEditor(DOC, [{ text: "a", ancestors: ROOT, n: 0 }]);
    await waitFor(() => expect(item("a").getAttribute("data-lx-fold")).toBe("folded"));
    caret(editor, textEnd(editor, "a"));
    act(() => { editor.view.dispatch(editor.state.tr.insertText("xyz")); });
    expect(item("axyz").getAttribute("data-lx-fold")).toBe("folded");
    expect(onFolds).toHaveBeenLastCalledWith([{ text: "axyz", ancestors: ROOT, n: 0 }]);
  });

  it("start a first child on Enter at the end of an unfolded parent (8a)", async () => {
    const { editor, onChange } = renderEditor(DOC);
    await waitFor(() => expect(item("a")).toBeTruthy());
    caret(editor, textEnd(editor, "a"));
    key("Enter");
    await waitFor(() => expect(onChange).toHaveBeenCalled());
    expect(editor.state.selection.$from.parent.content.size).toBe(0);
    act(() => { editor.view.dispatch(editor.state.tr.insertText("new")); });
    await waitFor(() => expect(markdownOf(onChange)).toBe("- a\n  - new\n  - a1\n  - a2\n  - a3\n- b\n  - b1\n- c\n"));
  });

  it("start a sibling after the subtree on Enter at the end of a folded parent (8a)", async () => {
    const { editor, onChange } = renderEditor(DOC, [{ text: "a", ancestors: ROOT, n: 0 }]);
    await waitFor(() => expect(item("a").getAttribute("data-lx-fold")).toBe("folded"));
    caret(editor, textEnd(editor, "a"));
    key("Enter");
    act(() => { editor.view.dispatch(editor.state.tr.insertText("new")); });
    await waitFor(() => expect(markdownOf(onChange)).toBe("- a\n  - a1\n  - a2\n  - a3\n- new\n- b\n  - b1\n- c\n"));
    expect(item("a").getAttribute("data-lx-fold")).toBe("folded");
  });

  it("join an item with children to the previous visible item on Backspace at its start, children following (8b)", async () => {
    const { editor, onChange } = renderEditor(DOC);
    await waitFor(() => expect(item("b")).toBeTruthy());
    caret(editor, textStart(editor, "b"));
    key("Backspace");
    await waitFor(() => expect(onChange).toHaveBeenCalled());
    expect(markdownOf(onChange)).toBe("- a\n  - a1\n  - a2\n  - a3b\n    - b1\n- c\n");
    expect(editor.state.selection.head).toBe(textEnd(editor, "a3b") - 1);
  });

  it("join into the previous item after a folded one, which keeps its fold, on Backspace (8b)", async () => {
    const { editor, onChange } = renderEditor(DOC, [{ text: "a", ancestors: ROOT, n: 0 }]);
    await waitFor(() => expect(item("a").getAttribute("data-lx-fold")).toBe("folded"));
    caret(editor, textStart(editor, "b"));
    key("Backspace");
    await waitFor(() => expect(onChange).toHaveBeenCalled());
    expect(markdownOf(onChange)).toBe("- ab\n  - a1\n  - a2\n  - a3\n  - b1\n- c\n");
    expect(item("ab").getAttribute("data-lx-fold")).toBe("folded");
  });

  it("leave Backspace to the editor for an item with no children (8b)", async () => {
    const { editor } = renderEditor("- a\n- b\n- c\n");
    await waitFor(() => expect(item("b")).toBeTruthy());
    caret(editor, textStart(editor, "b"));
    const before = editor.state.doc;
    expect(joinIntoPrevious(editor)).toBe(false);
    expect(editor.state.doc.eq(before)).toBe(true);
  });

  // Rule, from a reported bug: Backspace in an empty item removes only that item and puts the caret at the end of the
  // line above; it lifted the item a level out instead, taking the items after it along as its children.
  it("remove only an empty item on Backspace, the caret going to the end of the line above", async () => {
    const { editor, onChange } = renderEditor("- a\n  - a1\n  -\n  - a2\n- b\n");
    await waitFor(() => expect(item("a2")).toBeTruthy());
    caret(editor, emptyItemText(editor));
    key("Backspace");
    await waitFor(() => expect(onChange).toHaveBeenCalled());
    expect(markdownOf(onChange)).toBe("- a\n  - a1\n  - a2\n- b\n");
    expect(editor.state.selection.head).toBe(textEnd(editor, "a1"));
  });

  it("remove an empty only child with its list on Backspace, the caret going to the end of its parent's text", async () => {
    // Written as Markdown, `  -` right under `- a` underlines `a` as a heading, so Tab makes the empty child here.
    const { editor, onChange } = renderEditor("- a\n-\n- b\n");
    await waitFor(() => expect(item("b")).toBeTruthy());
    caret(editor, emptyItemText(editor));
    key("Tab");
    await waitFor(() => expect(item("a").querySelector("li")).toBeTruthy());
    key("Backspace");
    await waitFor(() => expect(markdownOf(onChange)).toBe("- a\n- b\n"));
    expect(editor.state.selection.head).toBe(textEnd(editor, "a"));
  });

  it("put the caret at the end of a folded item's own text, not its hidden children, when the empty item after it goes", async () => {
    const { editor, onChange } = renderEditor("- a\n  - a1\n-\n- b\n", [{ text: "a", ancestors: ROOT, n: 0 }]);
    await waitFor(() => expect(item("a").getAttribute("data-lx-fold")).toBe("folded"));
    caret(editor, emptyItemText(editor));
    key("Backspace");
    await waitFor(() => expect(onChange).toHaveBeenCalled());
    expect(markdownOf(onChange)).toBe("- a\n  - a1\n- b\n");
    expect(editor.state.selection.head).toBe(textEnd(editor, "a"));
    expect(item("a").getAttribute("data-lx-fold")).toBe("folded");
  });

  // Rule, the ask: Enter in an empty item adds another empty item at the same level, as Dynalist does, so several
  // empty items can stand in a row; it turned a top-level empty item into a paragraph and lifted a nested one a level out.
  it("add another empty item after an empty one on Enter, the caret going into it, so empty items stand in a row", async () => {
    const { editor, onChange } = renderEditor("- a\n-\n");
    await waitFor(() => expect(item("a")).toBeTruthy());
    caret(editor, emptyItemText(editor));
    key("Enter");
    key("Enter");
    act(() => { editor.view.dispatch(editor.state.tr.insertText("b")); });
    await waitFor(() => expect(markdownOf(onChange)).toBe("- a\n-\n-\n- b\n"));
  });

  it("add another empty child after an empty nested one on Enter, at its level", async () => {
    const { editor, onChange } = renderEditor("- a\n  - a1\n  -\n- b\n");
    await waitFor(() => expect(item("b")).toBeTruthy());
    caret(editor, emptyItemText(editor));
    key("Enter");
    act(() => { editor.view.dispatch(editor.state.tr.insertText("a2")); });
    await waitFor(() => expect(markdownOf(onChange)).toBe("- a\n  - a1\n  -\n  - a2\n- b\n"));
  });

  // Rule, the ask: an image put in a list item stays nested under that item's text. The editor's own split on Enter
  // handed it to the new item.
  it("start a sibling after an item's image on Enter at the end of its text, the image staying in the item", async () => {
    const { editor, onChange } = renderEditor("- a\n\n  ![](x.png)\n- b\n");
    await waitFor(() => expect(item("a")).toBeTruthy());
    caret(editor, textEnd(editor, "a"));
    key("Enter");
    act(() => { editor.view.dispatch(editor.state.tr.insertText("new")); });
    await waitFor(() => expect(markdownOf(onChange)).toBe("- a\n\n  ![](x.png)\n- new\n- b\n"));
  });

  it("revert an input rule on Backspace and take the key, so the browser deletes nothing more (f1)", async () => {
    const { editor } = renderEditor("a\n");
    await waitFor(() => expect(surface().querySelector("p")).toBeTruthy());
    caret(editor, 1);
    act(() => {
      for (const character of "# ") {
        const { from, to } = editor.state.selection;
        const insert = () => editor.state.tr.insertText(character, from, to);
        if (!editor.view.someProp("handleTextInput", (handle) => handle(editor.view, from, to, character, insert))) editor.view.dispatch(insert());
      }
    });
    expect(editor.state.doc.firstChild?.type.name).toBe("heading");
    let notPrevented = true;
    act(() => { notPrevented = fireEvent.keyDown(surface(), { key: "Backspace" }); });
    expect(editor.state.doc.firstChild?.type.name).toBe("paragraph");
    expect(editor.state.doc.textContent).toBe("# a");
    expect(notPrevented).toBe(false);
  });

  it("keep a fold made while writing an outline that began flat, and send it to the host (f1)", async () => {
    const { editor, onFolds } = renderEditor("- a\n- b\n");
    await waitFor(() => expect(item("b")).toBeTruthy());
    caret(editor, textStart(editor, "b"));
    key("Tab");
    await waitFor(() => expect(item("a").hasAttribute("data-lx-fold")).toBe(true));
    press(item("a"));
    await waitFor(() => expect(onFolds).toHaveBeenLastCalledWith([{ text: "a", ancestors: ROOT, n: 0 }]));
  });

  it("not fold the next sibling of a folded item that a join deleted (f2)", async () => {
    const { editor, onFolds } = renderEditor("- a\n  - a1\n- b\n  - b1\n- c\n  - c1\n", [{ text: "b", ancestors: ROOT, n: 0 }]);
    await waitFor(() => expect(item("b").getAttribute("data-lx-fold")).toBe("folded"));
    caret(editor, textStart(editor, "b"));
    key("Backspace");
    await waitFor(() => expect(item("a1b")).toBeTruthy());
    expect(item("c").getAttribute("data-lx-fold")).toBe("open");
    expect(onFolds).not.toHaveBeenCalledWith(expect.arrayContaining([expect.objectContaining({ text: "c" })]));
  });

  it("keep the children folded on the half of a folded parent that holds them when Enter splits it (f4)", async () => {
    const { editor } = renderEditor("- ab\n  - x\n- c\n", [{ text: "ab", ancestors: ROOT, n: 0 }]);
    await waitFor(() => expect(item("ab").getAttribute("data-lx-fold")).toBe("folded"));
    caret(editor, textStart(editor, "ab") + 1);
    key("Enter");
    await waitFor(() => expect(item("b")).toBeTruthy());
    expect(item("b").getAttribute("data-lx-fold")).toBe("folded");
    expect(item("a").hasAttribute("data-lx-fold")).toBe(false);
  });

  it("move an item at the top of a sublist into the previous parent's children, and the bottom one into the next's (8c)", async () => {
    const { editor, onChange } = renderEditor(DOC);
    await waitFor(() => expect(item("b1")).toBeTruthy());
    caret(editor, textEnd(editor, "b1"));
    key("ArrowUp", { ctrlKey: true, shiftKey: true });
    await waitFor(() => expect(onChange).toHaveBeenCalled());
    expect(markdownOf(onChange)).toBe("- a\n  - a1\n  - a2\n  - a3\n  - b1\n- b\n- c\n");
    caret(editor, textEnd(editor, "a1"));
    key("ArrowUp", { ctrlKey: true, shiftKey: true });
    await settle();
    expect(markdownOf(onChange)).toBe("- a\n  - a1\n  - a2\n  - a3\n  - b1\n- b\n- c\n");
  });

  it("move a last child down into the next parent's first place and stop at a top-level edge (8c)", async () => {
    const { editor, onChange } = renderEditor(DOC);
    await waitFor(() => expect(item("a3")).toBeTruthy());
    caret(editor, textEnd(editor, "a3"));
    key("ArrowDown", { ctrlKey: true, shiftKey: true });
    await waitFor(() => expect(onChange).toHaveBeenCalled());
    expect(markdownOf(onChange)).toBe("- a\n  - a1\n  - a2\n- b\n  - a3\n  - b1\n- c\n");
    caret(editor, textEnd(editor, "c"));
    key("ArrowDown", { ctrlKey: true, shiftKey: true });
    await settle();
    expect(markdownOf(onChange)).toBe("- a\n  - a1\n  - a2\n- b\n  - a3\n  - b1\n- c\n");
  });

  it("move a plain child into a checklist and leave a checklist behind", async () => {
    const { editor, onChange } = renderEditor("- a\n  - [X] done\n  - note\n- b\n  - [ ] next\n");
    caret(editor, textEnd(editor, "note"));
    move("ArrowDown");
    await expectWritten(editor, onChange, "- a\n  - [X] done\n- b\n  - note\n  - [ ] next\n");
    const list = editor.state.doc.firstChild!;
    expect(list.child(0).lastChild!.type.name).toBe("taskList");
    expect(list.child(1).lastChild!.type.name).toBe("bulletList");
    expect(editor.state.selection.head).toBe(textEnd(editor, "note"));
  });

  it.each([
    ["- [ ] t", "-", "- [ ] new"],
    ["- [ ] t", "- note", "- [ ] new"],
    ["- [ ] t", "- [X] note", "- [ ] new"],
    ["1) [X] t", "- note", "2) new"],
  ])("continue %s on Enter after moving %s up and removing it with Backspace", async (first, moved, next) => {
    const { editor, onChange } = renderEditor(`- [ ] a\n  ${first}\n- [ ] b\n\n  ${moved}`);
    caret(editor, moved === "-" ? emptyItemText(editor) : textEnd(editor, "note"));
    move("ArrowUp");
    expect(editor.state.doc.firstChild!.firstChild!.lastChild!.childCount).toBe(2);
    if (moved !== "-") {
      expect(editor.state.selection.head).toBe(textEnd(editor, "note"));
      act(() => { editor.commands.setTextSelection({ from: textStart(editor, "note"), to: editor.state.selection.head }); });
      key("Backspace");
    }
    expect(editor.state.selection.$head.parent.content.size).toBe(0);
    key("Backspace");
    expect(editor.state.selection.head).toBe(textEnd(editor, "t"));
    expect(editor.state.selection.$head.node(-2).childCount).toBe(1);
    key("Enter");
    act(() => { editor.view.dispatch(editor.state.tr.insertText("new")); });
    expect(editor.state.selection.head).toBe(textEnd(editor, "new"));
    await expectWritten(editor, onChange, `- [ ] a\n  ${first}\n  ${next}\n- [ ] b`);
  });

  it.each([
    [1, "Backspace", "b", 0, "t\n- [ ] b\n  - more"],
    [2, "Delete", "t", 1, "t\n- [ ] b"],
    [0, "Backspace", "note", 0, "t\n\n    note\n- [ ] b\n  - more"],
    [0, "Delete", "tnote", 1, "tnote\n- [ ] b\n  - more"],
    [0, "Tab", "note", 0, "t\n    - note\n- [ ] b\n  - more"],
    [0, "Shift-Tab", "note", 0, "t\n- note\n- [ ] b\n  - more"],
  ] as const)("refit a checklist after moving with %i blocks selected and pressing %s", async (blocks, op, line, offset, rest) => {
    const { editor, onChange } = renderEditor("- [ ] a\n  - [ ] t\n- [ ] b\n  - note\n  - more");
    caret(editor, textStart(editor, "note"));
    if (blocks) key("Escape");
    if (blocks === 2) key("ArrowDown", { shiftKey: true });
    move("ArrowUp");
    if (!blocks && op === "Delete") caret(editor, textEnd(editor, "t"));
    if (op === "Shift-Tab") key("Tab", { shiftKey: true });
    else key(op);
    expect(editor.state.selection.head).toBe(textStart(editor, line) + offset);
    await expectWritten(editor, onChange, `- [ ] a\n  - [ ] ${rest}`);
  });

  it("move a selection under the previous parent's tasks with its children still attached", async () => {
    const { editor, onChange } = renderEditor("- a\n  - [x] done\n- b\n  - note\n    - child\n  - [ ] next\n");
    caret(editor, textStart(editor, "note"));
    key(".", { ctrlKey: true, keyCode: 190 });
    key("Escape");
    key("ArrowDown", { shiftKey: true });
    move("ArrowUp");
    await expectWritten(editor, onChange, "- a\n  - [x] done\n  - note\n    - child\n  - [ ] next\n- b\n");
    expect(item("note").getAttribute("data-lx-fold")).toBe("folded");
    expect(selectedBlocks(editor.state.selection)?.map(({ node }) => node.firstChild!.textContent)).toEqual(["note", "next"]);
  });

  it.each([["*", "taskList"], ["1)", "orderedList"]])("keep %s when a checked child starts a new list", async (marker, type) => {
    const { editor, onChange } = renderEditor(`- a\n  ${marker} note\n  ${marker} [X] done\n- b\n`);
    caret(editor, textEnd(editor, "done"));
    move("ArrowDown");
    await expectWritten(editor, onChange, `- a\n  ${marker} note\n- b\n  ${marker} [X] done\n`);
    expect(editor.state.doc.firstChild!.child(1).lastChild!.type.name).toBe(type);
  });

  it.each(["ArrowDown", "ArrowUp"])("keep a task's plain child nested on Backspace just after a move with %s", async (arrow) => {
    const down = arrow === "ArrowDown";
    const task = "  - [X] task\n    - child\n";
    const kept = "- a\n  - keep\n";
    const { editor, onChange } = renderEditor(down ? `${kept}${task}- b\n` : `- b\n- a\n${task}  - keep\n`);
    caret(editor, textStart(editor, "task"));
    move(arrow);
    expect(editor.state.selection.head).toBe(textStart(editor, "task"));
    expect(editor.state.doc.firstChild!.child(down ? 1 : 0).lastChild!.type.name).toBe("taskList");
    key("Backspace");
    expect(editor.state.doc.firstChild!.childCount).toBe(2);
    act(() => { editor.view.dispatch(editor.state.tr.insertText("!")); });
    const joined = "- b!task\n  - child\n";
    await expectWritten(editor, onChange, down ? kept + joined : joined + kept);
  });

  it("make a checklist when a join leaves only the moved item's boxed children", async () => {
    const { editor, onChange } = renderEditor("- a\n  - note\n    - [X] done\n- b\n");
    caret(editor, textStart(editor, "note"));
    move("ArrowDown");
    key("Backspace");
    expect(editor.state.doc.firstChild!.child(1).lastChild!.type.name).toBe("taskList");
    await expectWritten(editor, onChange, "- a\n- bnote\n  - [X] done\n");
  });

  it("join plain children into a folded checklist without lifting them out of it", async () => {
    const { editor, onChange } = renderEditor("- a\n  - [ ] one\n- b\n  - two\n", [{ text: "a", ancestors: ROOT, n: 0 }]);
    caret(editor, textStart(editor, "b"));
    key("Backspace");
    expect(editor.state.doc.firstChild!.childCount).toBe(1);
    await expectWritten(editor, onChange, "- ab\n  - [ ] one\n  - two\n");
    expect(item("ab").getAttribute("data-lx-fold")).toBe("folded");
  });

  it("carry a fold with an item that moves", async () => {
    const { editor } = renderEditor(DOC, [{ text: "a", ancestors: ROOT, n: 0 }]);
    await waitFor(() => expect(item("a").getAttribute("data-lx-fold")).toBe("folded"));
    caret(editor, textEnd(editor, "a"));
    key("ArrowDown", { ctrlKey: true, shiftKey: true });
    await waitFor(() => expect(editor.state.doc.firstChild!.firstChild!.firstChild!.textContent).toBe("b"));
    expect(item("a").getAttribute("data-lx-fold")).toBe("folded");
    expect(item("b").getAttribute("data-lx-fold")).toBe("open");
  });

  it("unfold a folded sibling an item is indented under on Tab (8d)", async () => {
    const { editor, onChange } = renderEditor(DOC, [{ text: "a", ancestors: ROOT, n: 0 }]);
    await waitFor(() => expect(item("a").getAttribute("data-lx-fold")).toBe("folded"));
    caret(editor, textEnd(editor, "b"));
    key("Tab");
    await waitFor(() => expect(onChange).toHaveBeenCalled());
    expect(markdownOf(onChange)).toBe("- a\n  - a1\n  - a2\n  - a3\n  - b\n    - b1\n- c\n");
    await waitFor(() => expect(item("a").getAttribute("data-lx-fold")).toBe("open"));
  });

  // The approved spec's read-only point: a paper that cannot be edited still folds. Its surface is never focused,
  // so ⌘. and ⌘⇧. are read on the page, and only for a key pressed on the page itself or inside the editor.
  it("fold in a read-only file on ⌘⇧. and ⌘. pressed on the page", async () => {
    const { editor } = renderEditor(DOC, [], false);
    await waitFor(() => expect(item("a").getAttribute("data-lx-fold")).toBe("open"));
    act(() => { fireEvent.keyDown(document.body, { key: ">", ctrlKey: true, shiftKey: true }); });
    await waitFor(() => expect(item("a").getAttribute("data-lx-fold")).toBe("folded"));
    expect(item("b").getAttribute("data-lx-fold")).toBe("folded");
    act(() => { fireEvent.keyDown(document.body, { key: ">", ctrlKey: true, shiftKey: true }); });
    await waitFor(() => expect(item("a").getAttribute("data-lx-fold")).toBe("open"));
    caret(editor, textEnd(editor, "b"));
    act(() => { fireEvent.keyDown(document.body, { key: ".", ctrlKey: true }); });
    await waitFor(() => expect(item("b").getAttribute("data-lx-fold")).toBe("folded"));
    expect(item("a").getAttribute("data-lx-fold")).toBe("open");
  });

  it("leave a read-only file's items open for ⌘⇧. pressed in a text field outside the editor", async () => {
    renderEditor(DOC, [], false);
    await waitFor(() => expect(item("a").getAttribute("data-lx-fold")).toBe("open"));
    const field = document.body.appendChild(document.createElement("input"));
    try {
      act(() => { fireEvent.keyDown(field, { key: ">", ctrlKey: true, shiftKey: true }); });
      await settle();
      expect(item("a").getAttribute("data-lx-fold")).toBe("open");
      expect(item("b").getAttribute("data-lx-fold")).toBe("open");
    } finally {
      field.remove();
    }
  });

  // Rules: the captain's "编号的收起用一个圈来表示，感觉不是很好" and "所有的圆点都可以稍微再大一点点" (LATT-378).
  const ORDERED = "1. a\n   - a1\n2. b\n";
  const tags = () => surface().querySelectorAll(".lx-fold-tag");

  it("end a folded numbered item's first line with one ⋯ tag", async () => {
    renderEditor(ORDERED, [{ text: "a", ancestors: ROOT, n: 0 }]);
    await waitFor(() => expect(tags()).toHaveLength(1));
    expect(tags()[0]!.textContent).toBe("⋯");
    expect(tags()[0]!.closest("li")!.querySelector(":scope > p")!.contains(tags()[0]!)).toBe(true);
  });

  it("show no ⋯ on a folded bullet item or an open numbered one", async () => {
    renderEditor("- a\n  - a1\n", [{ text: "a", ancestors: ROOT, n: 0 }]);
    await waitFor(() => expect(surface().querySelector("li[data-lx-fold=folded]")).toBeTruthy());
    expect(tags()).toHaveLength(0);
    cleanup();
    renderEditor(ORDERED, []);
    await waitFor(() => expect(surface().querySelector("li[data-lx-fold=open]")).toBeTruthy());
    expect(tags()).toHaveLength(0);
  });

  // A task item in a numbered list draws its number (docs/guide/writing.md), so it folds as the numbered items do.
  it("end a folded task item's first line with one ⋯ tag in a numbered list", async () => {
    renderEditor("1. a\n2. [ ] b\n   - b1\n", [{ text: "b", ancestors: ROOT, n: 0 }]);
    await waitFor(() => expect(surface().querySelector("li[data-type=taskItem][data-lx-fold=folded]")).toBeTruthy());
    expect(tags()).toHaveLength(1);
    expect(surface().querySelector("li[data-type=taskItem]")!.contains(tags()[0]!)).toBe(true);
  });

  it("unfold the item when its ⋯ tag is pressed", async () => {
    const { onFolds } = renderEditor(ORDERED, [{ text: "a", ancestors: ROOT, n: 0 }]);
    await waitFor(() => expect(tags()).toHaveLength(1));
    act(() => { fireEvent.mouseDown(tags()[0]!); });
    await waitFor(() => expect(onFolds).toHaveBeenLastCalledWith([]));
    await waitFor(() => expect(tags()).toHaveLength(0));
  });

  it("leave the ⋯ tag out of the Markdown", async () => {
    const { editor } = renderEditor(ORDERED, [{ text: "a", ancestors: ROOT, n: 0 }]);
    await waitFor(() => expect(tags()).toHaveLength(1));
    expect(editor.state.doc.textContent).not.toContain("⋯");
    expect(editor.getText()).not.toContain("⋯");
  });
});
