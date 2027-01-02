/**
 * After the host undoes an edit, the caret is where that edit was, so what is
 * written next lands there: a paragraph added after an undo stays its own
 * paragraph, also above HTML that is never closed. For a wide search, set
 * LATTICE_ROUNDTRIP_RUNS and LATTICE_ROUNDTRIP_SEED.
 */
import { act, cleanup, render, screen } from "@testing-library/react";
import type { Node as PmNode } from "@tiptap/pm/model";
import { Selection, TextSelection } from "@tiptap/pm/state";
import type { Editor } from "@tiptap/react";
import fc from "fast-check";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { VisualMarkdownEditorProps } from "../visual-editor-props";
import { LatticeVisualMarkdownEditor } from "./lattice-visual-editor";
import { markdownFile, TYPED } from "./roundtrip-random-cases";

const RUNS = Number(process.env.LATTICE_ROUNDTRIP_RUNS ?? 0);
const SEED = Number(process.env.LATTICE_ROUNDTRIP_SEED ?? 1);

const surface = () => screen.getByRole("textbox", { name: "Markdown document editor" }) as HTMLElement & { editor: Editor };

/**
 * A host holding the file, which the test undoes and redoes a turn after the
 * editor asked: in one turn, the text published and the text put back would
 * reach the editor as no change at all.
 */
function renderHost(file: string) {
  const past: string[] = [];
  const future: string[] = [];
  let text = file;
  let view: ReturnType<typeof render> | null = null;
  const props: Omit<VisualMarkdownEditorProps, "text"> = {
    activePath: "notes.md",
    onChangeMarkdown: vi.fn((next: string) => {
      past.push(text);
      future.length = 0;
      text = next;
      view!.rerender(element());
      return true;
    }),
    onUndo: () => true,
    onRedo: () => true,
  };
  const element = () => <LatticeVisualMarkdownEditor {...props} text={text} />;
  view = render(element());
  const step = async (key: "Mod-z" | "Mod-Shift-z") => {
    const [from, to] = key === "Mod-z" ? [past, future] : [future, past];
    press(surface().editor, key);
    await settle();
    await act(async () => {
      const next = from.pop();
      if (next === undefined) return;
      to.push(text);
      text = next;
      view!.rerender(element());
    });
    await settle();
  };
  return { get text() { return text; }, get editor() { return surface().editor; }, undo: () => step("Mod-z"), redo: () => step("Mod-Shift-z") };
}

/** Let the host's text reach the editor, which loads it in a microtask. */
const settle = () => act(async () => { await Promise.resolve(); });

/** The ends of the paragraphs that are lines of the document itself. */
function paragraphEnds(doc: PmNode) {
  const ends: number[] = [];
  doc.forEach((node, offset) => {
    if (node.type.name === "paragraph" && node.childCount) ends.push(offset + node.nodeSize - 1);
  });
  return ends;
}

function press(editor: Editor, key: string) {
  act(() => { editor.commands.keyboardShortcut(key); });
}

function type(editor: Editor, text: string) {
  act(() => { editor.view.dispatch(editor.state.tr.insertText(text)); });
}

function caretAt(editor: Editor, pos: number) {
  act(() => { editor.view.dispatch(editor.state.tr.setSelection(TextSelection.create(editor.state.doc, pos))); });
}

/** HTML that a blank line does not end, closed nowhere below. */
const OPEN_TAIL = fc.constantFrom("", "<!-- note\n\nbelow", "<!-- note", "<pre>\nx", "<![CDATA[ x");
const openFile = fc.record({ head: markdownFile, tail: OPEN_TAIL, last: fc.boolean() }).map(({ head, tail, last }) => {
  const body = head.replace(/\r\n/g, "\n").replace(/\n+$/, "");
  if (!tail) return `Alpha.\n\n${body}\n`;
  return last ? `${body}\n\nAlpha.\n\n${tail}` : `Alpha.\n\n${tail}\n\n${body}`;
});

afterEach(cleanup);

describe("adding a paragraph after an undo", () => {
  async function undoThenAdd(file: string, which: number) {
    cleanup();
    const host = renderHost(file);
    const { editor } = host;
    const ends = paragraphEnds(editor.state.doc);
    fc.pre(ends.length > 0);
    const end = ends[which % ends.length]!;
    const context = `\nfile: ${JSON.stringify(file)}\nparagraph end: ${end}`;

    caretAt(editor, end);
    type(editor, "xyz");
    await host.undo();
    // An edit the serializer spells by rewriting its block undoes to the file's own bytes all the same.
    expect(host.text, context).toBe(file);
    const { selection } = editor.state;
    expect({ from: selection.from, to: selection.to }, context).toEqual({ from: end, to: end });

    press(editor, "Enter");
    type(editor, TYPED);
    const added = editor.state.selection.$from.parent;
    expect(added.textContent, context).toBe(TYPED);
    // Undo again publishes the pending edit first; redo brings it back to read.
    await host.undo();
    await host.redo();
    expect(host.text, context).toMatch(new RegExp(`(^|\\n)${TYPED}(\\n\\n|\\n?$)`));
    let shown = 0;
    surface().editor.state.doc.forEach((node) => { if (node.type.name === "paragraph" && node.textContent === TYPED) shown += 1; });
    expect(shown, context).toBe(1);
  }

  it("writes it where the undone edit was, as its own paragraph", async () => {
    await fc.assert(fc.asyncProperty(openFile, fc.nat(20), undoThenAdd), { seed: SEED, numRuns: RUNS || 60 });
  }, RUNS ? 3_600_000 : 60_000);

  it("keeps a blank line between the new paragraph and an unclosed comment", async () => {
    await undoThenAdd("Alpha.\n\n<!-- note\n\nbelow", 0);
  });

  it("puts the caret back where text was removed or brought back", async () => {
    const host = renderHost("Alpha.\n\n<!-- note\n\nbelow");
    const { editor } = host;
    const end = Selection.atStart(editor.state.doc).$from.end();
    caretAt(editor, end);
    act(() => { editor.view.dispatch(editor.state.tr.delete(end - 3, end)); });
    await host.undo();
    expect(editor.state.selection.from).toBe(end);
    await host.redo();
    expect(editor.state.selection.from).toBe(end - 3);
  });
});
