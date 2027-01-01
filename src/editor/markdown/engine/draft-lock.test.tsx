/**
 * Timed drafting in the visual page, rule 1 of the approved feature: "during a
 * draft, local input only adds at the writing point; the text before and after
 * it stays as it was". Checked on every Markdown the editor publishes, over a
 * random mix of typing, composition, Enter, Shift+Enter, paste, refused keys
 * and commands, caret moves and collaborator edits, several of them between
 * two publications, with a fixed seed. What the page shows must also be what
 * the file reads back as.
 */
import { act, cleanup, render, screen } from "@testing-library/react";
import { TextSelection } from "@tiptap/pm/state";
import type { Editor } from "@tiptap/react";
import fc from "fast-check";
import { afterEach, describe, expect, it, vi } from "vitest";
import { isAccent } from "../../draft-accent";
import { draftKey, showsSame } from "./draft-lock";
import { LatticeVisualMarkdownEditor } from "./lattice-visual-editor";
import { openMarkdown } from "./markdown-document";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", async (importOriginal) => ({ ...(await importOriginal<typeof import("@tauri-apps/api/core")>()), invoke }));

afterEach(cleanup);

/** Blocks the serializer would reflow or restyle if it rewrote them. */
const DOCUMENT = "# Notes on *drift*\n\nA paragraph that the author\nwrapped by hand, with **[a link](u)** in it.\n\n* first item\n* second item\n\n```py\nx = 1\n```\n\n| a | b |\n|---|---|\n| c | d |\n\n> quoted words\n\n- parent\n  - child\n\nLast line, 最后一行。\n";
const POINTS = ["by hand", "in it.", "first item", "x = 1", "| c", "最后一行。", "Notes on", "quoted words", "second item", "- parent"].map((mark) => DOCUMENT.indexOf(mark) + mark.length);

const LETTERS = /[a-z中文好é]/g;
const word = fc.stringMatching(/^[a-z]{1,4}$/);
const action = fc.oneof(
  { weight: 6, arbitrary: fc.record({ kind: fc.constant("type" as const), text: fc.oneof(word, fc.constantFrom(" ", "中", "文好", "- ", "# ", "**", "*", "|", "`", "[", "\\", "1. ", "> ", ".", "<b>")) }) },
  { weight: 3, arbitrary: fc.record({ kind: fc.constant("enter" as const), shift: fc.boolean() }) },
  { weight: 1, arbitrary: fc.record({ kind: fc.constant("compose" as const), text: fc.constantFrom("中", "文好", "中文") }) },
  { weight: 1, arbitrary: fc.record({ kind: fc.constant("paste" as const), text: fc.constantFrom("pasted", "two\nlines", "\n\n- list\n", "**bold**") }) },
  { weight: 1, arbitrary: fc.record({ kind: fc.constant("accent" as const) }) },
  { weight: 2, arbitrary: fc.record({ kind: fc.constant("refused" as const), how: fc.constantFrom("Backspace", "Delete", "cut", "deleteRange", "selectAll", "bold", "join") }) },
  { weight: 1, arbitrary: fc.record({ kind: fc.constant("chosen" as const), text: fc.constantFrom("中文", "文好") }) },
  { weight: 1, arbitrary: fc.record({ kind: fc.constant("caret" as const), at: fc.nat(200) }) },
  { weight: 1, arbitrary: fc.record({ kind: fc.constant("collaborator" as const), before: fc.boolean(), crossing: fc.boolean() }) },
);

type Action = typeof action extends fc.Arbitrary<infer Value> ? Value : never;

const steps = (item: fc.Arbitrary<Action>) => fc.array(fc.tuple(item, fc.boolean()), { minLength: 1, maxLength: 14 });

/** A draft from `start`, or a page still being read when `start` is null. */
function run(start: number | null, document = DOCUMENT) {
  const file = { text: document, at: start ?? 0 };
  let locked = start != null;
  let caret = [0, 0];
  const violations: string[] = [];
  let typed = "";
  let flush: () => boolean = () => true;
  // What the native owner does with `md:change`: the addition goes to its own writing point,
  // which a collaborator's text may have moved since the page's `expected`.
  const publish = (next: string, expected: string, draft = { at: -1, replaced: "" }) => {
    if (!locked) {
      file.text = next;
      return true;
    }
    const { at, replaced } = draft;
    const head = expected.slice(0, at - replaced.length);
    const tail = expected.slice(at);
    const stale = expected !== file.text;
    const from = file.at - replaced.length;
    const written = next.slice(head.length, next.length - tail.length);
    if (at < 0 || (replaced && !isAccent(replaced, written)) || (!stale && at !== file.at) || file.text.slice(from, file.at) !== replaced || !next.startsWith(head) || !next.endsWith(tail)) {
      violations.push(JSON.stringify({ at, fileAt: file.at, replaced, stale, was: file.text.slice(from, file.at), next: next.slice(at - 12, at + 12) }));
      return false;
    }
    file.text = file.text.slice(0, from) + written + file.text.slice(file.at);
    file.at = from + written.length;
    return true;
  };
  const view = () => (
    <LatticeVisualMarkdownEditor
      text={file.text}
      activePath="notes.md"
      draft={locked ? { at: file.at, onRefused: () => undefined } : undefined}
      onCaretChange={(row, column) => { caret = [row, column]; }}
      onChangeMarkdown={publish}
      onFlushPendingChange={(next) => { if (next) flush = next; }}
      onUndo={() => true}
      onRedo={() => true}
    />
  );
  const { rerender } = render(view());
  const { editor } = screen.getByRole("textbox", { name: "Markdown document editor" }) as HTMLElement & { editor: Editor };
  /**
   * Whether the page and the file must read alike: plain words at a line's end. Mid-line, a new line
   * takes the rest of the line out of its heading or list, as in the source editor.
   */
  let plain = start == null || document[start] === "\n";
  const unlike: string[] = [];
  const settle = async () => {
    await act(async () => {
      const shown = editor?.state.doc;
      const before = file.text;
      flush();
      if (plain && shown && locked && file.text !== before) {
        const opened = openMarkdown(file.text, editor.schema, {});
        if ("unavailable" in opened || !showsSame(opened.doc, shown)) unlike.push(file.text);
      }
      // The host hands its new text back, as the app does.
      rerender(view());
      await Promise.resolve();
    });
  };
  const key = (name: string, shiftKey = false) => {
    const event = new KeyboardEvent("keydown", { key: name, shiftKey });
    editor.view.someProp("handleKeyDown", (handle) => handle(editor.view, event));
  };
  /** Start drafting at the caret the host was told. */
  const lock = async () => {
    await settle();
    const lines = file.text.split("\n").slice(0, caret[0]);
    file.at = lines.reduce((sum, line) => sum + line.length + 1, 0) + caret[1]!;
    locked = true;
    await settle();
  };
  /** A held key's accent takes the place of the letter before the caret. */
  const accent = (letter: string) => {
    const { view: page } = editor;
    const pos = page.state.selection.from;
    const start = page.domAtPos(pos - 1);
    const end = page.domAtPos(pos);
    const event = new InputEvent("beforeinput", { inputType: "insertReplacementText", data: letter, cancelable: true, bubbles: true });
    Object.defineProperty(event, "getTargetRanges", { value: () => [{ startContainer: start.node, startOffset: start.offset, endContainer: end.node, endOffset: end.offset }] });
    page.dom.dispatchEvent(event);
    page.someProp("handleTextInput", (handle) => handle(page, pos - 1, pos, letter, () => page.state.tr));
  };
  const step = (item: Action) => {
    const { view: page } = editor;
    // Typed Markdown means more in the file than the letters on the page, and a
    // collaborator's text is in the file before it is on the page.
    plain &&= item.kind !== "collaborator" && !("text" in item && !/^[a-z中文好é]*$/.test(item.text));
    if (item.kind === "type") {
      for (const character of item.text) {
        key(character);
        const { from, to } = page.state.selection;
        const insert = () => page.state.tr.insertText(character, from, to);
        if (!page.someProp("handleTextInput", (handle) => handle(page, from, to, character, insert))) page.dispatch(insert());
      }
      typed += item.text;
    } else if (item.kind === "enter") {
      const before = editor.state.doc;
      key("Enter", item.shift);
      const { doc, selection } = editor.state;
      if (doc !== before && draftKey.getState(editor.state)!.pos !== selection.from) violations.push("the writing point stayed behind Enter");
    } else if (item.kind === "compose" || item.kind === "chosen") {
      page.dom.dispatchEvent(new CompositionEvent("compositionstart"));
      const from = page.state.selection.from;
      // Marked text first, then the commit replacing it.
      page.dispatch(page.state.tr.insertText("zhong", from).setMeta("composition", 1));
      page.dispatch(page.state.tr.insertText(item.text, from, from + 5).setMeta("composition", 1));
      page.dom.dispatchEvent(new CompositionEvent("compositionend", { data: item.text }));
      typed += item.text;
      if (item.kind === "chosen") {
        // A command on the word just chosen, before anything else is typed.
        const chosen = editor.state.doc;
        editor.commands.setTextSelection({ from, to: from + item.text.length });
        editor.commands.toggleBold();
        if (!editor.state.doc.eq(chosen)) violations.push(`a command changed ${item.text}`);
      }
    } else if (item.kind === "paste") {
      const event = { clipboardData: { getData: () => item.text, items: [], files: [], types: ["text/plain"] }, preventDefault: () => undefined } as unknown as ClipboardEvent;
      page.someProp("handlePaste", (handle) => handle(page, event, page.state.doc.slice(0, 0)));
      typed += item.text;
    } else if (item.kind === "refused") {
      if (item.how === "cut") {
        editor.commands.selectAll();
        page.dom.dispatchEvent(new Event("cut", { bubbles: true, cancelable: true }));
      } else if (item.how === "deleteRange") {
        editor.commands.deleteRange({ from: 1, to: Math.min(12, page.state.doc.content.size) });
      } else if (item.how === "selectAll") {
        editor.commands.selectAll();
        editor.commands.deleteSelection();
      } else if (item.how === "bold") {
        editor.commands.selectAll();
        editor.commands.toggleBold();
      } else if (item.how === "join") {
        editor.commands.joinBackward();
      } else {
        key(item.how);
      }
    } else if (item.kind === "accent") {
      step({ kind: "type", text: "e" });
      accent("é");
      typed = `${typed.slice(0, -1)}é`;
    } else if (item.kind === "caret") {
      const at = Math.min(item.at + 1, page.state.doc.content.size - 1);
      page.dispatch(page.state.tr.setSelection(TextSelection.near(page.state.doc.resolve(at))));
    } else {
      if (item.before) {
        file.text = `Added above.\n\n${file.text}`;
        file.at += "Added above.\n\n".length;
      } else {
        file.text = `${file.text}\nAdded below.\n`;
      }
      // Crossing: the page publishes against its old text before this arrives.
      if (!item.crossing) rerender(view());
    }
  };
  const rows = () => editor.view.dom.querySelectorAll("tr").length;
  /** The page reads the file as it shows it, a new line still waiting for its words aside. */
  const readsBack = () => {
    const opened = openMarkdown(file.text, editor.schema, {});
    return !("unavailable" in opened) && showsSame(opened.doc, editor.state.doc);
  };
  const waiting = () => {
    const { pos } = draftKey.getState(editor.state)!;
    const $pos = editor.state.doc.resolve(pos);
    return $pos.parent.content.size === 0 || $pos.nodeBefore?.type.name === "hardBreak";
  };
  return { file, violations, unlike, settle, step, lock, caret: () => caret, typed: () => typed, readsBack, waiting, rows, editor };
}

describe("drafting in the visual page", () => {
  it("only ever adds at the writing point", async () => {
    await fc.assert(
      // Half the runs type plain words only, so the page and the file can be compared throughout.
      fc.asyncProperty(fc.constantFrom(...POINTS), fc.oneof(steps(action), steps(action.filter((item) => item.kind !== "collaborator" && !("text" in item && !/^[a-z中文好é]*$/.test(item.text))))), async (start, actions) => {
        cleanup();
        const draft = run(start);
        await draft.settle();
        const rows = draft.rows();
        for (const [item, pause] of actions) {
          act(() => draft.step(item));
          expect(draft.rows()).toBe(rows);
          if (pause) await draft.settle();
          expect(draft.violations).toEqual([]);
          expect(draft.unlike).toEqual([]);
        }
        await draft.settle();
        await draft.settle();
        expect(draft.violations).toEqual([]);
        expect(draft.unlike).toEqual([]);
        if (!draft.waiting()) expect([draft.readsBack(), draft.file.text]).toEqual([true, draft.file.text]);
        // A line break inside a paragraph never ends one.
        if (!draft.typed().includes("\\")) expect(draft.file.text).not.toMatch(/\\\n(\n|$)/);
        // Nothing typed is lost or written twice.
        const added = draft.file.text.replace(/Added (above|below)\.|&#x20;/g, "");
        const expected = DOCUMENT.match(LETTERS)!.length + (draft.typed().match(LETTERS)?.length ?? 0);
        expect(added.match(LETTERS)?.length).toBe(expected);
      }),
      { seed: 0x4c41_5454, numRuns: 150 },
    );
  }, 120_000);
});

/** The review's cases: each starts where the reader's caret is, as the app does. */
describe("where a draft starts, and what it writes there", () => {
  type Page = ReturnType<typeof run>;
  const drafted = async (document: string, caret: (editor: Editor) => number, act_: (page: Page) => void) => {
    const page = run(null, document);
    await page.settle();
    act(() => { const at = caret(page.editor); page.editor.commands.setTextSelection(at); });
    await page.lock();
    act(() => act_(page));
    await page.settle();
    await page.settle();
    expect(page.violations).toEqual([]);
    return page.file.text;
  };
  const endOfFirst = (editor: Editor) => editor.state.doc.child(0).nodeSize - 1;
  const type = (text: string): Action => ({ kind: "type", text });
  const enter: Action = { kind: "enter", shift: false };

  it.each([
    ["a table", "| a |\n| --- |\n| b |"],
    ["code", "```py\nx = 1\n```"],
    ["a formula", "$$\nx\n$$"],
    ["a rule", "---"],
  ])("writes under %s on an empty line below it", async (_, block) => {
    for (const rest of ["", "\n\nafter"]) {
      cleanup();
      const written = await drafted(`intro\n\n${block}${rest}\n`, (editor) => {
        const at = editor.state.doc.child(0).nodeSize + editor.state.doc.child(1).nodeSize;
        editor.commands.insertContentAt(at, { type: "paragraph" });
        return at + 1;
      }, (page) => page.step(type("new")));
      expect(written).toBe(`intro\n\n${block}\n\nnew${rest}\n`);
    }
  });

  it.each(["*drift*", "**drift**", "`drift`", "[drift](u)"])("writes after a line's closing %s", async (end) => {
    const written = await drafted(`say ${end}\n`, endOfFirst, (page) => { page.step(enter); page.step(type("next")); });
    expect(written).toBe(`say ${end}\n\nnext\n`);
  });

  it.each(["## Title", "- item", "**bold**"])("writes %s after Enter as typed", async (text) => {
    const written = await drafted("intro\n", endOfFirst, (page) => { page.step(enter); page.step(type(text)); });
    expect(written).toBe(`intro\n\n${text}\n`);
  });

  it.each(["| a |\n| --- |\n| b |", "$$\nx\n$$", "---"])("writes on the source's blank line under %s", async (block) => {
    const page = run(`intro\n\n${block}\n\n`.length, `intro\n\n${block}\n\n`);
    await page.settle();
    act(() => page.step(type("new")));
    // Shown under the block from the start, not inside it.
    expect(page.editor.state.doc.lastChild!.textContent).toBe("new");
    await page.settle();
    expect(page.file.text).toBe(`intro\n\n${block}\n\nnew`);
  });

  it("swaps the letter a held key accents", async () => {
    const written = await drafted("intro\n", endOfFirst, (page) => { page.step(enter); page.step(type("caf")); page.step({ kind: "accent" }); });
    expect(written).toBe("intro\n\ncafé\n");
  });

  it("keeps a heading on one line", async () => {
    const written = await drafted("# Title\n", endOfFirst, (page) => { page.step({ kind: "enter", shift: true }); page.step(type("s")); });
    expect(written).toBe("# Titles\n");
  });

  it("writes inside a code block from its last line's end", async () => {
    const written = await drafted("```py\nx = 1\n```\n", endOfFirst, (page) => page.step(type("y")));
    expect(written).toBe("```py\nx = 1y\n```\n");
  });

  it.each(["   ", "\t", " \tx"])("writes after %j, not in the closing fence", async (line) => {
    const written = await drafted(`  ~~~py\n${line}\n~~~`, endOfFirst, (page) => page.step(type("y")));
    expect(written).toBe(`  ~~~py\n${line}y\n~~~`);
  });

  it.each([true, false])("does not leave a code block, as Shift+Enter would (%s)", async (shift) => {
    const written = await drafted("```py\nx = 1\n```\n", endOfFirst, (page) => { page.step({ kind: "enter", shift }); page.step(type("y")); });
    expect(written).toBe(shift ? "```py\nx = 1y\n```\n" : "```py\nx = 1\ny\n```\n");
  });

  it("stays in an empty item the file already holds", async () => {
    const written = await drafted("- one\n- \n", (editor) => editor.state.doc.content.size - 3, (page) => { page.step(enter); page.step(type("two")); });
    expect(written).toBe("- one\n- two\n");
  });

  // Where a draft starts on a line the reader just opened (LATT-997 spec 2), with and without text below.
  const newLine = (mark: string) => (editor: Editor) => {
    let end = 0;
    editor.state.doc.descendants((node, pos) => { if (node.isText && node.text === mark) end = pos + node.nodeSize; });
    editor.commands.setTextSelection(end);
    if (!editor.commands.splitListItem("listItem")) editor.commands.splitBlock();
    return editor.state.selection.from;
  };

  it.each([
    ["- one", "- one\n- new"],
    ["1. one", "1. one\n2. new"],
    ["  - one", "  - one\n  - new"],
  ])("writes in the new empty item under %s", async (block, expected) => {
    for (const rest of ["", "\n\nafter"]) {
      cleanup();
      expect(await drafted(`${block}${rest}\n`, newLine("one"), (page) => page.step(type("new")))).toBe(`${expected}${rest}\n`);
    }
  });

  it.each(["> one", "> [!NOTE]\n> one", "  > one"])("writes on the line opened under %s, not after its words", async (block) => {
    const written = await drafted(`${block}\n\nafter\n`, newLine("one"), (page) => page.step(type("new")));
    expect(written).toBe(`${block}\n>\n> new\n\nafter\n`);
  });

  const emptyBlock = (name: string) => (editor: Editor) => {
    let inside = 0;
    // A cell always holds a paragraph, one deeper.
    editor.state.doc.descendants((node, pos) => { if (!inside && node.type.name === name && !node.textContent) inside = pos + (name === "tableCell" ? 2 : 1); });
    return inside;
  };

  it("moves the writing point from the preceding paragraph into an empty indented fence", async () => {
    const page = run(null, "intro\n\n  ~~~py\n~~~");
    await page.settle();
    act(() => { page.editor.commands.setTextSelection(endOfFirst(page.editor)); });
    expect(page.caret()).toEqual([0, 5]);
    act(() => { page.editor.commands.setTextSelection(emptyBlock("codeBlock")(page.editor)); });
    await page.lock();
    expect(page.file.at).toBe("intro\n\n  ~~~py".length);
    expect(page.editor.state.selection.$from.parent.type.name).toBe("codeBlock");
    act(() => page.step(type("run")));
    await page.settle();
    expect(page.file.text).toBe("intro\n\n  ~~~py\n  run\n~~~");
    act(() => page.step(type("ner")));
    await page.settle();
    expect(page.file.text).toBe("intro\n\n  ~~~py\n  runner\n~~~");
    expect(page.editor.state.selection.$from.parent.textContent).toBe("runner");
    expect(page.violations).toEqual([]);
    expect(page.unlike).toEqual([]);
    expect(page.readsBack()).toBe(true);
  });

  it("drafts in an unclosed fence after changing its language without losing the final CRLF", async () => {
    const page = run(null, "intro\r\n\r\n  ~~~py\r\n");
    const { editor } = page;
    await page.settle();
    const code = emptyBlock("codeBlock")(editor);
    act(() => {
      editor.commands.setTextSelection(code);
      editor.commands.updateAttributes("codeBlock", { language: "python" });
    });
    await page.settle();
    expect(page.file.text).toBe("intro\r\n\r\n  ~~~python\r\n");
    act(() => { editor.commands.setTextSelection(endOfFirst(editor)); });
    act(() => { editor.commands.setTextSelection(code); });
    await page.lock();
    expect(editor.state.selection.$from.parent.type.name).toBe("codeBlock");
    act(() => page.step(type("run")));
    await page.settle();
    expect(page.file.text).toBe("intro\r\n\r\n  ~~~python\r\n  run\r\n");
    expect(page.violations).toEqual([]);
    expect(page.unlike).toEqual([]);
    expect(page.readsBack()).toBe(true);
  });

  it.each([
    ["heading", "intro\n\n## \n\nafter\n", "intro\n\n## new\n\nafter\n"],
    ["heading", "#\n\nafter\n", "# new\n\nafter\n"],
    ["codeBlock", "intro\n\n```py\n```\n", "intro\n\n```py\nnew\n```\n"],
    ["codeBlock", "intro\n  ~~~py\n~~~\nafter", "intro\n  ~~~py\n  new\n~~~\nafter"],
    ["tableCell", "| a | b |\n| --- | --- |\n| c |  |\n", "| a | b |\n| --- | --- |\n| c | new |\n"],
    ["tableCell", "| a    | b    |\n| :--- | ---- |\n| c    |      |\n", "| a    | b    |\n| :--- | ---- |\n| c    | new     |\n"],
    ["tableCell", "|a|b|\n|---|---|\n|c||\n", "|a|b|\n|---|---|\n|c|new|\n"],
    ["paragraph", "-   one\n-\n-   two\n", "-   one\n- new\n-   two\n"],
  ])("writes inside an empty %s", async (name, document, expected) => {
    expect(await drafted(document, emptyBlock(name), (page) => page.step(type("new")))).toBe(expected);
  });

  it("writes after the space a sentence ends with, once that is published", async () => {
    const written = await drafted("Some sentence.\n", (editor) => {
      editor.commands.setTextSelection(endOfFirst(editor));
      editor.commands.insertContent(" more ");
      return editor.state.selection.from;
    }, (page) => page.step(type("new")));
    expect(written).toBe("Some sentence. more new\n");
  });

  const spaceAfter = (mark: string) => (editor: Editor) => {
    let end = 0;
    editor.state.doc.descendants((node, pos) => { if (node.isText && node.text === mark) end = pos + node.nodeSize; });
    editor.commands.setTextSelection(end);
    editor.commands.insertContent(" ");
    return editor.state.selection.from;
  };

  it("writes on its own item after a space, with another item below", async () => {
    const written = await drafted("- foo\n- bar\n", spaceAfter("foo"), (page) => page.step(type("new")));
    expect(written).toBe("- foo new\n- bar\n");
  });

  it("keeps the caret on the last item after a space, where Enter makes the next one", async () => {
    const written = await drafted("- one\n- foo\n", spaceAfter("foo"), (page) => { page.step(enter); page.step(type("new")); });
    expect(written).toBe("- one\n- foo\n- new\n");
  });

  it("starts a new paragraph from a line of spaces", async () => {
    const written = await drafted("intro\n", (editor) => {
      editor.commands.setTextSelection(endOfFirst(editor));
      editor.commands.splitBlock();
      editor.commands.insertContent(" ");
      return editor.state.selection.from;
    }, (page) => page.step(type("new")));
    expect(written).toBe("intro\n\nnew\n");
  });

  it("starts on the line a Shift+Enter opened", async () => {
    const written = await drafted("intro\n", (editor) => {
      editor.commands.setTextSelection(endOfFirst(editor));
      editor.commands.setHardBreak();
      return editor.state.selection.from;
    }, (page) => page.step(type("new")));
    expect(written).toBe("intro\\\nnew\n");
  });

  it("starts after a Shift+Enter and a space", async () => {
    const written = await drafted("intro\n", (editor) => {
      editor.commands.setTextSelection(endOfFirst(editor));
      editor.commands.setHardBreak();
      editor.commands.insertContent(" ");
      return editor.state.selection.from;
    }, (page) => page.step(type("new")));
    expect(written).toBe("intro\\\n new\n");
  });

  it("leaves no backslash when Enter follows a Shift+Enter and a space", async () => {
    const page = run(null, "intro\n");
    await page.settle();
    act(() => { page.editor.commands.setTextSelection(endOfFirst(page.editor)); });
    await page.lock();
    act(() => { page.step({ kind: "enter", shift: true }); page.step(type(" ")); });
    await page.settle();
    act(() => { page.step(enter); page.step(type("new")); });
    await page.settle();
    await page.settle();
    expect(page.violations).toEqual([]);
    expect(page.file.text).toBe("intro\n\nnew\n");
  });

  it.each(["_it_", "**Note:**"])("adds no space before punctuation typed after %s", async (line) => {
    const written = await drafted(`${line}\n`, endOfFirst, (page) => page.step(type(",")));
    expect(written).toBe(`${line},\n`);
  });

  it.each(["see", "word ".repeat(120) + "see"])("starts after a citation just inserted after %#", async (line) => {
    const written = await drafted(`${line}\n`, (editor) => {
      editor.commands.setTextSelection(endOfFirst(editor));
      editor.commands.insertContent({ type: "latticeCitation", attrs: { label: "@key", href: PAPER } });
      return editor.state.selection.from;
    }, (page) => page.step(type("new")));
    expect(written).toBe(`${line}[@key](${PAPER})new\n`);
  });

  it("starts a new quote line from a line of spaces", async () => {
    const written = await drafted("> one\n", (editor) => {
      newLine("one")(editor);
      editor.commands.insertContent(" ");
      return editor.state.selection.from;
    }, (page) => page.step(type("new")));
    expect(written).toBe("> one\n>\n> new\n");
  });

  it.each(["## ", "- ", "---"])("keeps writing at %s once it is published, with text below", async (mark) => {
    const page = run(null, "intro\n\nafter\n");
    await page.settle();
    act(() => { page.editor.commands.setTextSelection(endOfFirst(page.editor)); });
    await page.lock();
    act(() => { page.step(enter); page.step(type(mark)); });
    await page.settle();
    // On the line just made, not at the page's end.
    expect(page.editor.state.selection.from).toBeLessThan(page.editor.state.doc.content.size - "after".length - 1);
    act(() => page.step(type("new")));
    await page.settle();
    await page.settle();
    expect(page.violations).toEqual([]);
    expect(page.file.text).toBe(mark === "---" ? "intro\n\n---\n\nnew\n\nafter\n" : `intro\n\n${mark}new\n\nafter\n`);
  });

  it("escapes a pipe typed in an aligned table's cell", async () => {
    const table = "| a    | b |\n| :--- | - |\n| c    | d |";
    const written = await drafted(`${table}\n`, (editor) => {
      let end = 0;
      editor.state.doc.descendants((node, pos) => { if (node.isText && node.text === "c") end = pos + 1; });
      return end;
    }, (page) => page.step(type("|")));
    expect(written).toBe(`${table.replace("| c ", "| c\\| ")}\n`);
  });
});

const PAPER = ".research/papers/x/paper.md";

/** Markup a caret can stand against: breaks, links, emphasis, code, quotes, lists, a table, a citation and an image. */
const EVERYWHERE = "# Title with **bold**\n\nFirst line\\\nsecond, a [link](u) and `code` here.\n\n[link](u) opens this line  \n**bold** after two spaces, *it* [@doe](.research/papers/x/paper.md) ![alt](a.png) end.\n\n> quoted *words*\n> next **bold** line\n\n- item **one**\n- two [x](y) `z` end\n  - child\n\n1. first\\\n   more\n\n| a | b |\n|---|---|\n| c **d** | [e](f) |\n\n```\ncode\n```\n\n**Note:**\n\n_it_\n\n> **foo (bar)**\n\nnoted[^1] before **bold** and [link](u)\n\n[^1]: the note\n";

/** Each character, atom and block edge of a page with its marks, and how many of them precede `caret`. */
function shown(doc: Editor["state"]["doc"], caret = -1) {
  const tokens: string[] = [];
  let index = -1;
  const visit = (node: Editor["state"]["doc"], pos: number) => {
    const marks = node.marks.map((mark) => mark.type.name).filter((name) => name !== "latticeSource").sort().join();
    if (node.isText) {
      for (let at = 0; at < node.text!.length; at += 1) {
        if (pos + at === caret) index = tokens.length;
        tokens.push(`${node.text![at]}|${marks}`);
      }
      return;
    }
    if (pos === caret) index = tokens.length;
    if (node.isLeaf) { tokens.push(`@${node.type.name}|${marks}`); return; }
    tokens.push(`<${node.type.name}`);
    node.forEach((child, offset) => visit(child, pos + 1 + offset));
    if (pos + node.nodeSize - 1 === caret) index = tokens.length;
    tokens.push(">");
  };
  doc.forEach((child, offset) => visit(child, offset));
  return { tokens, index };
}

describe("starting a draft at any caret position", () => {
  it("writes the word at the caret, or on a new line, and leaves the rest as it was, at every position", async () => {
    const first = run(null, EVERYWHERE);
    await first.settle();
    const cases: { position: number; newLine: boolean }[] = [];
    first.editor.state.doc.descendants((node, pos) => {
      if (!node.inlineContent) return true;
      for (let at = pos + 1; at <= pos + 1 + node.content.size; at += 1) cases.push({ position: at, newLine: false });
      const $pos = first.editor.state.doc.resolve(pos);
      if (!node.type.spec.code && $pos.parent.type.spec.tableRole == null) cases.push({ position: pos + 1 + node.content.size, newLine: true });
      return false;
    });
    const failures: string[] = [];
    for (const { position, newLine } of cases) {
      cleanup();
      const page = run(null, EVERYWHERE);
      await page.settle();
      const before = shown(page.editor.state.doc, position);
      const $pos = page.editor.state.doc.resolve(position);
      const formats = $pos.marks().map((mark) => mark.type.name);
      act(() => { page.editor.commands.setTextSelection(position); });
      await page.lock();
      act(() => {
        if (newLine) page.step({ kind: "enter", shift: false });
        page.step({ kind: "type", text: "zq" });
      });
      await page.settle();
      await page.settle();
      const opened = openMarkdown(page.file.text, page.editor.schema, {});
      const after = "unavailable" in opened ? [] : shown(opened.doc).tokens;
      const at = after.findIndex((token, index) => token.startsWith("z|") && after[index + 1]?.startsWith("q|"));
      const word = after.slice(at, at + 2);
      // What is new is one run: the word, and for a new line the blocks around it.
      const added = after.length - before.tokens.length;
      // After formatting that a letter would undo, the word needs a space of its own.
      const spaced = !newLine && at === before.index + 1 && after[before.index] === " |";
      const from = newLine || spaced ? before.index : at;
      const onlyAdded = [0, 1, 2, 3].some((shift) => [...after.slice(0, from + shift), ...after.slice(from + shift + added)].join(" ") === before.tokens.join(" "));
      const holds = page.violations.length === 0
        && at >= 0 && (newLine ? at >= before.index : spaced ? added === 3 : at === before.index && added === 2)
        && word.every((token) => token.split("|")[1]!.split(",").every((mark) => !mark || (!newLine && formats.includes(mark))))
        && onlyAdded;
      if (!holds) failures.push(`${position}${newLine ? " Enter" : ""} after ${JSON.stringify($pos.parent.textBetween(0, $pos.parentOffset, " ", "@"))}: ${JSON.stringify(page.file.text === EVERYWHERE ? "unchanged" : page.file.text.split("\n").find((line) => line.includes("zq")) ?? page.file.text)}`);
    }
    expect(failures.join("\n")).toBe("");
  }, 280_000);
});
