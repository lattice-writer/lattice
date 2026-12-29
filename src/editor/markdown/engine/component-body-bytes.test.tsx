/**
 * An edit inside a `<details>` block or a component changes only what it
 * touched: every other line of the body keeps its bytes (spec R-RT-1).
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { act, cleanup, render, screen, waitFor } from "@testing-library/react";
import type { Node as PmNode } from "@tiptap/pm/model";
import type { Editor } from "@tiptap/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { dispatchBlocks, duplicateSelected } from "./block-copy";
import { moveRun, runAt, type Drop } from "./block-move";
import { selectBlocks } from "./block-selection";
import { LatticeVisualMarkdownEditor } from "./lattice-visual-editor";

vi.mock("@tauri-apps/api/core", async (importOriginal) => ({ ...(await importOriginal<typeof import("@tauri-apps/api/core")>()), invoke: vi.fn() }));

afterEach(cleanup);

/** Hand-aligned as a writer leaves it; the serializer would pad it differently. */
const TABLE = "| Name     |     Score |\n|:---------|----------:|\n| delta    |         1 |";
const HTML = '<iframe src="https://example.com/frame"   width="600"></iframe>';
const LIST = "*   one   spaced\n*   two   spaced";

const details = (...blocks: string[]) => `<details>\n<summary>More</summary>\n\n${blocks.join("\n\n")}\n\n</details>`;

function open(text: string) {
  const onChange = vi.fn((_markdown: string, _previous: string) => true);
  render(<LatticeVisualMarkdownEditor text={text} activePath="notes.md" onChangeMarkdown={onChange} onUndo={() => true} onRedo={() => true} />);
  const editor = (screen.getByRole("textbox", { name: "Markdown document editor" }) as HTMLElement & { editor: Editor }).editor;
  return { editor, onChange };
}

function positionOf(editor: Editor, match: (node: PmNode) => boolean): number {
  let found = -1;
  editor.state.doc.descendants((node, pos) => {
    if (found < 0 && match(node)) found = pos;
    return found < 0;
  });
  if (found < 0) throw new Error("no such node");
  return found;
}
const textblock = (editor: Editor, text: string) => positionOf(editor, (node) => node.isTextblock && node.textContent === text);
const ofType = (editor: Editor, type: string) => positionOf(editor, (node) => node.type.name === type);

/** Type at the end of the paragraph reading `text`. */
const type = (editor: Editor, text: string, typed: string) => act(() => {
  editor.commands.insertContentAt(textblock(editor, text) + 1 + text.length, typed);
});

const duplicate = (editor: Editor, position: number) => act(() => {
  const node = editor.state.doc.nodeAt(position)!;
  editor.view.dispatch(editor.state.tr.setSelection(selectBlocks(editor.state.doc, position, position + node.nodeSize)!));
  duplicateSelected(editor);
});

const move = (editor: Editor, position: number, drop: Drop) => act(() => {
  expect(dispatchBlocks(editor, (state) => moveRun(state, runAt(state, position), drop))).toBe(true);
});

const written = (onChange: ReturnType<typeof open>["onChange"], markdown: string) =>
  waitFor(() => expect(onChange.mock.lastCall?.[0]).toBe(markdown));

describe.each([["LF", "\n"], ["CRLF", "\r\n"]])("an edit inside a details block (%s)", (_name, ending) => {
  const file = (text: string) => text.replace(/\n/g, ending);

  it("keeps the other blocks as typed, through one publication after another", async () => {
    const { editor, onChange } = open(file(`Before\n\n${details("Intro", TABLE, HTML, LIST)}\n\nAfter\n`));
    type(editor, "Intro", "x");
    await written(onChange, file(`Before\n\n${details("Introx", TABLE, HTML, LIST)}\n\nAfter\n`));
    type(editor, "Introx", "y");
    await written(onChange, file(`Before\n\n${details("Introxy", TABLE, HTML, LIST)}\n\nAfter\n`));
  });

  it("copies a table with its own lines", async () => {
    const { editor, onChange } = open(file(`${details("Intro", TABLE)}\n`));
    duplicate(editor, ofType(editor, "table"));
    await written(onChange, file(`${details("Intro", TABLE, TABLE)}\n`));
    type(editor, "Intro", "x");
    await written(onChange, file(`${details("Introx", TABLE, TABLE)}\n`));
  });

  it("moves a block, and the list items in it, with their own lines", async () => {
    const { editor, onChange } = open(file(`${details("Intro", TABLE, LIST)}\n`));
    move(editor, ofType(editor, "table"), { kind: "gap", pos: textblock(editor, "Intro") });
    await written(onChange, file(`${details(TABLE, "Intro", LIST)}\n`));
    duplicate(editor, positionOf(editor, (node) => node.type.name === "listItem"));
    await written(onChange, file(`${details(TABLE, "Intro", "*   one   spaced\n*   one   spaced\n*   two   spaced")}\n`));
  });

  it("carries a table into the block and out of it unchanged", async () => {
    const { editor, onChange } = open(file(`${TABLE}\n\n${details("Intro")}\n\nAfter\n`));
    move(editor, ofType(editor, "table"), { kind: "gap", pos: textblock(editor, "Intro") });
    await written(onChange, file(`${details(TABLE, "Intro")}\n\nAfter\n`));
    move(editor, ofType(editor, "table"), { kind: "gap", pos: editor.state.doc.content.size });
    await written(onChange, file(`${details("Intro")}\n\nAfter\n\n${TABLE}\n`));
  });

  it("copies the whole block as it now reads", async () => {
    const { editor, onChange } = open(file(`${details("Intro", TABLE)}\n`));
    type(editor, "Intro", "x");
    await written(onChange, file(`${details("Introx", TABLE)}\n`));
    duplicate(editor, ofType(editor, "latticeComponent"));
    await written(onChange, file(`${details("Introx", TABLE)}\n\n${details("Introx", TABLE)}\n`));
  });
});

describe("an edit inside a component", () => {
  it("writes each of two like blocks from its own source", async () => {
    const padded = "| Name  | Score |\n|:------|------:|\n| delta |     1 |";
    const two = (second: string) => `${details("Intro", TABLE)}\n\n${details(second, padded)}\n`;
    const { editor, onChange } = open(two("Other"));
    type(editor, "Other", "x");
    await written(onChange, two("Otherx"));
    type(editor, "Otherx", "y");
    await written(onChange, two("Otherxy"));
  });

  it.each([
    ["a callout", (body: string) => `<Callout type="note">\n\n${body}\n\n</Callout>\n`],
    ["a details block inside a callout", (body: string) => `<Callout type="note">\n\n${details(body)}\n\n</Callout>\n`],
    ["a details block under a changed neighbour", (body: string) => `${details(body)}\n${"\n"}Tail\n`],
  ])("keeps the other blocks of %s", async (_name, wrap) => {
    const { editor, onChange } = open(wrap(`Intro\n\n${TABLE}`));
    type(editor, "Intro", "x");
    await written(onChange, wrap(`Introx\n\n${TABLE}`));
  });
});
