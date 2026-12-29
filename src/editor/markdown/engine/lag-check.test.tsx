/**
 * The lags reported on 0.41.0: selecting a long passage or a list item was
 * slow, a press on a selected item's text did not put the caret there, and
 * entering a list item first showed only the last line of its title.
 */
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { NodeSelection, TextSelection } from "@tiptap/pm/state";
import type { Editor } from "@tiptap/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { LatticeVisualMarkdownEditor } from "./lattice-visual-editor";

const reads = vi.hoisted(() => ({ count: 0 }));
vi.mock("./markdown-document", async (importOriginal) => {
  const real = await importOriginal<typeof import("./markdown-document")>();
  return { ...real, readFragment: (...args: Parameters<typeof real.readFragment>) => { reads.count += 1; return real.readFragment(...args); } };
});

// Three levels, with a table inside a second-level item.
const OUTLINE = "# Reading plan\n\n- Week one\n  - Read the survey\n    - Note the open questions\n    - List the datasets\n  - Compare the methods\n\n    | Method | Year |\n    | ------ | ---- |\n    | First  | 2023 |\n    | Second | 2025 |\n\n    - Write down the gaps\n- Week two\n  - Draft the outline\n";
const surface = () => screen.getByRole("textbox", { name: "Markdown document editor" }) as HTMLElement & { editor: Editor };
const rowOf = (text: string) => [...surface().querySelectorAll("li")].find((li) => li.querySelector(":scope > p")?.textContent === text) as HTMLElement;
const before = (editor: Editor, li: HTMLElement) => editor.state.doc.resolve(editor.view.posAtDOM(li, 0)).before();

async function open() {
  const onCaretChange = vi.fn();
  render(
    <div className="editor-doc-scroll" data-testid="scroller">
      <LatticeVisualMarkdownEditor text={OUTLINE} activePath="notes.md" onChangeMarkdown={() => true} onUndo={() => true} onRedo={() => true} onCaretChange={onCaretChange} editable
        listFolds={{ folds: [], onChange: () => {}, zoom: null, fileName: "notes.md", onZoom: () => {} }} />
    </div>,
  );
  await waitFor(() => expect(rowOf("Week one")).toBeTruthy());
  return surface().editor;
}
/** Lay the rows out one under another (jsdom has no layout) and rest the pointer in the gutter beside `li`. */
async function hover(li: HTMLElement) {
  const rows = [...surface().querySelectorAll("li")];
  const top = (row: HTMLElement) => 100 + 30 * rows.indexOf(row as HTMLLIElement);
  for (const row of rows) {
    const height = 30 * (1 + row.querySelectorAll("li").length);
    vi.spyOn(row, "getBoundingClientRect").mockReturnValue(new DOMRect(120, top(row), 400, height));
    vi.spyOn(row.querySelector("p")!, "getBoundingClientRect").mockReturnValue(new DOMRect(120, top(row), 400, 28));
  }
  for (const list of surface().querySelectorAll("ul")) {
    const own = list.querySelector("li")!;
    vi.spyOn(list, "getBoundingClientRect").mockReturnValue(new DOMRect(100, top(own), 420, 30 * list.querySelectorAll("li").length));
  }
  fireEvent.mouseMove(surface(), { clientX: 60, clientY: top(li) + 10 });
  return screen.findByRole("button", { name: "Focus on this item" });
}

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

describe("selecting a block", () => {
  it.each(["Week one", "Read the survey", "Note the open questions", "Compare the methods"])("reads no Markdown again to say where the caret is: %s", async (text) => {
    const editor = await open();
    const at = before(editor, rowOf(text));
    reads.count = 0;
    act(() => editor.view.dispatch(editor.state.tr.setSelection(NodeSelection.create(editor.state.doc, at))));
    expect(reads.count).toBe(0);
  });

  it("puts the caret where the text is pressed while the block menu is open, even when a move without a button comes first", async () => {
    const editor = await open();
    const row = rowOf("Week two");
    await hover(row);
    const grip = screen.getByRole("button", { name: "Select list item" });
    fireEvent.pointerDown(grip, { button: 0, clientY: 0 });
    fireEvent.pointerUp(window, { clientY: 0 });
    await screen.findByRole("menuitem", { name: "Duplicate" });
    // Radix listens for a press outside from the next task on.
    await act(() => new Promise((done) => setTimeout(done, 0)));
    const at = before(editor, row) + 5;
    vi.spyOn(editor.view, "posAtCoords").mockReturnValue({ pos: at, inside: at - 1 });
    const target = row.querySelector("p")!;
    const place = { button: 0, clientX: 150, clientY: 110 };
    fireEvent.pointerDown(target, place);
    fireEvent.mouseDown(target, { ...place, buttons: 1, detail: 1 });
    fireEvent.mouseMove(target, { ...place, buttons: 0 });
    fireEvent.mouseUp(target, place);
    fireEvent.click(target, place);
    await waitFor(() => expect(screen.queryByRole("menuitem", { name: "Duplicate" })).toBeNull());
    await act(() => new Promise((done) => setTimeout(done, 60)));
    expect(editor.state.selection).toBeInstanceOf(TextSelection);
    expect(editor.state.selection.from).toBe(at);
  });
});

describe("growing a text selection", () => {
  it("does not measure again, character by character, the paragraphs already selected", async () => {
    const lines = Array.from({ length: 41 }, (_, index) => `Paragraph ${index} says what the reader should check before going on.`);
    render(<LatticeVisualMarkdownEditor text={lines.join("\n\n")} activePath="notes.md" onChangeMarkdown={() => true} onUndo={() => true} onRedo={() => true} editable />);
    await waitFor(() => expect(surface().querySelectorAll("p").length).toBe(41));
    const { editor } = surface();
    // jsdom has no layout: one line per paragraph, 8px a character.
    const paragraphs = [...surface().querySelectorAll("p")];
    let calls = 0;
    const list = (...rects: DOMRect[]) => rects as unknown as DOMRectList;
    const had = Object.getOwnPropertyDescriptor(Range.prototype, "getClientRects");
    Range.prototype.getClientRects = function (this: Range) {
      calls += 1;
      const row = paragraphs.findIndex((paragraph) => paragraph.contains(this.startContainer));
      return row < 0 ? list() : list(new DOMRect(8 * this.startOffset, 30 * row, 8 * (this.endOffset - this.startOffset), 20));
    };
    try {
      const paragraphEnd = (row: number) => editor.view.posAtDOM(paragraphs[row]!, 0) + lines[row]!.length;
      const callsToSelect = async (row: number) => {
        calls = 0;
        act(() => {
          editor.view.focus();
          editor.view.dispatch(editor.state.tr.setSelection(TextSelection.create(editor.state.doc, 1, paragraphEnd(row))));
        });
        await act(() => new Promise((done) => setTimeout(done, 80)));
        return calls;
      };
      expect(await callsToSelect(38)).toBeGreaterThan(0);
      // One more paragraph: 39 selected ones to look at again, one to measure. Searching both ends of a 66-character line takes over ten calls.
      expect(await callsToSelect(39)).toBeLessThan(39 * 3);
    } finally {
      if (had) Object.defineProperty(Range.prototype, "getClientRects", had);
      else delete (Range.prototype as Partial<Range>).getClientRects;
    }
  });
});

describe("entering a list item", () => {
  it("shows the item from its title at once: the page at its top and the pressed button gone", async () => {
    await open();
    const scroller = screen.getByTestId("scroller");
    const button = await hover(rowOf("Note the open questions"));
    scroller.scrollTop = 455;
    fireEvent.click(button);
    expect(scroller.scrollTop).toBe(0);
    expect(document.querySelector(".lx-md-zoom-focus")).toBeNull();
  });
});
