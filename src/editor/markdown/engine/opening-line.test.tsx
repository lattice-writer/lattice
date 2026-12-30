/**
 * The empty line at the top of a document, taken out from the keyboard. The reported case is a line left above a
 * list; before this it could only be removed by selecting the block: "如果最开头有空行，我希望能直接回车删掉这一行"
 * (read as the Mac's Delete key, which is Backspace; Enter still adds lines).
 */
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { Selection } from "@tiptap/pm/state";
import type { Editor } from "@tiptap/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { LatticeVisualMarkdownEditor } from "./lattice-visual-editor";
import { openMarkdown, serializeMarkdown } from "./markdown-document";

vi.mock("@tauri-apps/api/core", async (importOriginal) => ({ ...(await importOriginal<typeof import("@tauri-apps/api/core")>()), invoke: vi.fn() }));

const surface = () => screen.getByRole("textbox", { name: "Markdown document editor" }) as HTMLElement & { editor: Editor };

/** List folds on, as the app passes them: their Backspace keys are part of what a list item does. */
function renderEditor(text: string): Editor {
  render(<LatticeVisualMarkdownEditor text={text} activePath="notes.md" onChangeMarkdown={() => true} onUndo={() => true} onRedo={() => true} listFolds={{ folds: [], onChange: () => {} }} />);
  return surface().editor;
}

const press = (key: string) => act(() => void fireEvent.keyDown(surface(), { key }));

/** An empty paragraph at `pos` with the caret in it: what Enter at the start of a line leaves above it. */
const emptyLine = (editor: Editor, pos: number) => act(() => {
  editor.chain().command(({ tr }) => {
    tr.insert(pos, editor.schema.nodes.paragraph!.create());
    return true;
  }).setTextSelection(pos + 1).run();
});

/** What saving `editor`'s document writes over the file `text`. */
function saved(editor: Editor, text: string): string {
  const opened = openMarkdown(text, editor.schema);
  if ("unavailable" in opened) throw new Error(opened.unavailable);
  return serializeMarkdown(editor.state.doc, opened.baseline).text;
}

/** A caret, not a selected block, at the start of what now opens the document below `above`. */
function expectCaretAtStart(editor: Editor, above = 0) {
  const { selection, doc } = editor.state;
  expect(selection.empty).toBe(true);
  expect(selection.from).toBeGreaterThanOrEqual(above);
  expect(selection.from).toBeLessThan(above + doc.resolve(above).nodeAfter!.nodeSize);
  expect(selection.$from.parent.inlineContent ? selection.$from.parentOffset : selection.from - above).toBe(0);
}

afterEach(cleanup);

const BELOW: [string, string][] = [
  ["a paragraph", "Survey plan for the spring.\n"],
  ["a heading", "# Survey plan\n"],
  ["a list", "- Survey plan\n- Collect papers\n"],
  ["a table", "| Run | Loss |\n| --- | --- |\n| MoE | 2.1 |\n"],
  ["a formula", "$$\nL' = C'\n$$\n"],
  ["a picture", "![Loss curve](figures/loss.png)\n"],
  ["an embedded page", '<iframe src="figures/loss.html"></iframe>\n'],
  ["a code block", "```python\nprint(1)\n```\n"],
  ["a rule", "---\n\nAfter the rule.\n"],
  ["a callout", '<Callout type="note">\nText with **bold**.\n</Callout>\n'],
];

describe("an empty line at the top of the document", () => {
  describe("Backspace", () => {
    it.each(BELOW)("goes, above %s, leaving the file as it was and the caret on what follows", (_name, text) => {
      const editor = renderEditor(text);
      const before = editor.state.doc;
      emptyLine(editor, 0);
      press("Backspace");
      expect(editor.state.doc.eq(before)).toBe(true);
      expect(saved(editor, text)).toBe(text);
      expectCaretAtStart(editor);
    });

    it("goes under frontmatter, without the caret entering the YAML", () => {
      const text = "---\ntitle: Survey plan\n---\n\nCollect papers.\n";
      const editor = renderEditor(text);
      const before = editor.state.doc;
      const frontmatter = before.firstChild!.nodeSize;
      emptyLine(editor, frontmatter);
      press("Backspace");
      expect(editor.state.doc.eq(before)).toBe(true);
      expect(saved(editor, text)).toBe(text);
      expectCaretAtStart(editor, frontmatter);
    });

    it("goes from the top of a quote and of a list item", () => {
      for (const [text, pos] of [["> Related work comes first.\n", 1], ["- Survey plan\n- Collect papers\n", 2]] as const) {
        const editor = renderEditor(text);
        const before = editor.state.doc;
        emptyLine(editor, pos);
        press("Backspace");
        expect(editor.state.doc.eq(before)).toBe(true);
        expect(editor.state.selection.from).toBe(Selection.atStart(before).from);
        cleanup();
      }
    });
  });

  // Forward delete already took the line out; what it got wrong was leaving the formula or rule below selected.
  it.each(BELOW.filter(([name]) => name === "a formula" || name === "a rule"))("goes on Delete above %s, with a caret rather than the block selected", (_name, text) => {
    const editor = renderEditor(text);
    const before = editor.state.doc;
    emptyLine(editor, 0);
    press("Delete");
    expect(editor.state.doc.eq(before)).toBe(true);
    expect(saved(editor, text)).toBe(text);
    expectCaretAtStart(editor);
  });

  it("goes one line a press when there are several", () => {
    const text = "- Survey plan\n";
    const editor = renderEditor(text);
    const before = editor.state.doc;
    emptyLine(editor, 0);
    emptyLine(editor, 0);
    emptyLine(editor, 0);
    press("Backspace");
    press("Backspace");
    press("Backspace");
    expect(editor.state.doc.eq(before)).toBe(true);
  });

  it("goes when it is an emptied first item with items under it, which take its place", () => {
    const text = "- Survey plan\n  - Collect papers\n";
    const editor = renderEditor(text);
    act(() => void editor.chain().setTextSelection({ from: 3, to: 3 + "Survey plan".length }).deleteSelection().run());
    press("Backspace");
    expect(saved(editor, text)).toBe("- Collect papers\n");
    expectCaretAtStart(editor);
  });
});
