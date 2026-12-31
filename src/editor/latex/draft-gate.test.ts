import { deleteCharBackward, deleteLine, history, historyKeymap } from "@codemirror/commands";
import { EditorSelection, EditorState, type Extension } from "@codemirror/state";
import { EditorView, keymap, runScopeHandlers } from "@codemirror/view";
import { afterEach, describe, expect, it } from "vitest";

import { hostExternalChange } from "../host-change";
import { draftGate, draftOutbox, draftPoint, setDraft, settleComposition, type PageEdit } from "./draft-gate";
import { latexEditorExtensions, type LatexEditorLiveData } from "./latex-editor";
import { latex } from "./latex-language";
import { latexVisual } from "./visual/latex-visual";

const views: EditorView[] = [];
afterEach(() => { for (const view of views.splice(0)) view.destroy(); });

const refused: string[] = [];
const DATA = { citationKeys: [], citations: [], references: [], unusedLabels: [], unusedCitations: [], localMacros: [], graphicsRoots: [], projectPaths: [], spellingWords: [] };
function page(doc: string, point: number, sent: PageEdit[] = [], extra: Extension[] = []) {
  const outbox = draftOutbox((edit) => sent.push(edit));
  let last = doc;
  const view = new EditorView({
    parent: document.body,
    state: EditorState.create({
      doc,
      selection: { anchor: point },
      extensions: [
        // As the island's editor has them, under the gate.
        history(),
        keymap.of(historyKeymap),
        draftGate({ refused: (kind) => refused.push(kind), composing: () => {} }),
        latex(),
        latexVisual({ data: () => DATA, loadImage: async () => null, open: () => {}, readFile: async () => "" }),
        ...latexEditorExtensions({ live: { current: DATA as LatexEditorLiveData }, currentPath: "main.tex", spellcheck: false, texlab: false }),
        EditorView.updateListener.of((update) => {
          if (!update.docChanged) return;
          const next = update.state.doc.toString();
          if (!update.transactions.some((tr) => tr.annotation(hostExternalChange))) outbox.change(update.view, next, last);
          last = next;
        }),
        ...extra,
      ],
    }),
  });
  views.push(view);
  // Something to undo from before the draft: a letter deleted ahead of the point.
  view.dispatch({ changes: { from: point, insert: "Z" } });
  view.dispatch({ selection: { anchor: point + 1, head: point }, userEvent: "select" });
  view.dispatch({ changes: { from: point, to: point + 1 }, userEvent: "delete.backward" });
  last = doc;
  view.dispatch(setDraft(point));
  sent.length = 0;
  return { view, outbox };
}

/** Type as the DOM does: through the input handlers, over the selection. */
function type(view: EditorView, text: string, from = view.state.selection.main.from, to = view.state.selection.main.to) {
  const fallback = () => view.state.update({ changes: { from, to, insert: text }, userEvent: "input.type" });
  if (!view.state.facet(EditorView.inputHandler).some((handle) => handle(view, from, to, text, fallback))) view.dispatch(fallback());
}

function compose(view: EditorView, from: number, to: number, insert: string) {
  view.dispatch({ changes: { from, to, insert }, selection: { anchor: from + insert.length }, userEvent: "input.type.compose" });
}

/** A key as the page gets it: the editor's bindings first, then the browser typing what none took. */
function keystroke(view: EditorView, key: string, init: KeyboardEventInit = {}) {
  const event = new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ...init });
  view.contentDOM.dispatchEvent(event);
  if (!event.defaultPrevented && key.length === 1) type(view, key);
}

const press = (view: EditorView, key: string, init: KeyboardEventInit = {}) =>
  runScopeHandlers(view, new KeyboardEvent("keydown", { key, ...init }), "editor");

/** The page's clipboard, as a paste or cut event carries it. */
function clipboard(view: EditorView, type: "paste" | "cut", text: string) {
  const data: Record<string, string> = { "text/plain": text, "text/html": `<b>${text}</b>` };
  const event = new Event(type, { bubbles: true, cancelable: true });
  Object.defineProperty(event, "clipboardData", {
    value: {
      items: [{ type: "image/png" }, { type: "text/plain" }],
      getData: (kind: string) => data[kind] ?? "",
      setData: (kind: string, value: string) => { data[kind] = value; },
      clearData: () => { for (const kind of Object.keys(data)) delete data[kind]; },
    },
  });
  view.contentDOM.dispatchEvent(event);
  return data["text/plain"];
}

/** The history keys and the system's Undo and Redo, `history()`'s two ways in. */
const HISTORY = [
  (view: EditorView) => press(view, "u", { ctrlKey: true }),
  (view: EditorView) => press(view, "u", { altKey: true }),
  (view: EditorView) => view.contentDOM.dispatchEvent(new InputEvent("beforeinput", { inputType: "historyUndo", bubbles: true, cancelable: true })),
  (view: EditorView) => view.contentDOM.dispatchEvent(new InputEvent("beforeinput", { inputType: "historyRedo", bubbles: true, cancelable: true })),
];

/** A seeded generator, so a failure names a run that can be repeated. */
function random(seed: number) {
  return (below: number) => {
    seed = (Math.imul(seed, 48271) >>> 0) % 0x7fffffff;
    return seed % below;
  };
}

const WORDS = ["a", " ", "中", "{", "$", "\\item ", "\\begin{itemize}", "}", "word"];
const START = "\\section{引言}\nBefore $x$ here.\n\\begin{itemize}\n  \\item one\n\\end{itemize}\nAfter \\textbf{bold} text.\n";

describe("drafting on the LaTeX page", () => {
  // LATT-997 spec 1 and 22: while drafting, local input only inserts at the
  // writing point; text before and after it changes only from outside.
  it("lets local input only insert at the writing point", () => {
    const next = random(20261228);
    for (let run = 0; run < 60; run += 1) {
      const point = next(START.length + 1);
      const { view } = page(START, point);
      let before = START.slice(0, point);
      let after = START.slice(point);
      for (let step = 0; step < 40; step += 1) {
        const length = view.state.doc.length;
        const a = next(length + 1);
        const b = next(length + 1);
        const [from, to] = [Math.min(a, b), Math.max(a, b)];
        const word = WORDS[next(WORDS.length)];
        const action = next(12);
        if (action === 0) view.dispatch({ selection: EditorSelection.range(from, to) });
        else if (action === 1) {
          if (word.length === 1) keystroke(view, word);
          else type(view, word);
          before += word;
        } else if (action === 2) {
          keystroke(view, "Enter", { shiftKey: next(2) === 1 });
          before += `\n${/^[ \t]*/.exec(before.slice(before.lastIndexOf("\n") + 1))![0]}`;
        } else if (action === 3) {
          // A composition anywhere, committed: its text ends up at the point.
          compose(view, from, from, "ni");
          compose(view, from, from + 2, "你");
          settleComposition(view);
          before += "你";
        } else if (action === 4) view.dispatch({ changes: { from, to }, userEvent: "delete.backward" });
        else if (action === 5) view.dispatch({ changes: { from, to, insert: word }, userEvent: "input.complete" });
        else if (action === 6) view.dispatch({ changes: { from, to, insert: word } });
        else if (action === 7) view.dispatch({ changes: { from, to }, userEvent: "delete.cut" });
        else if (action === 8) { deleteCharBackward(view); deleteLine(view); }
        else if (action === 9) {
          // Plain text only, at the point, even with an image on the clipboard.
          clipboard(view, "paste", word);
          before += word;
        } else if (action === 10) {
          refused.length = 0;
          if (next(2)) {
            expect(clipboard(view, "cut", "kept")).toBe("kept");
            expect(refused).toEqual(["cut"]);
          } else {
            HISTORY[next(HISTORY.length)](view);
            expect(refused).toEqual(["undo"]);
          }
        } else {
          // A collaborator or the Agent, at any place outside the point.
          const at = next(before.length + after.length + 1);
          view.dispatch({ changes: { from: at, insert: word }, annotations: hostExternalChange.of(true) });
          if (at <= before.length) before = before.slice(0, at) + word + before.slice(at);
          else after = after.slice(0, at - before.length) + word + after.slice(at - before.length);
        }
        const where = `seed 20261228, run ${run}, step ${step}, action ${action}`;
        expect(view.state.doc.toString(), where).toBe(before + after);
        expect(draftPoint(view.state), where).toBe(before.length);
      }
      view.destroy();
    }
  });

  it("says why an image is not pasted", () => {
    const { view } = page("ab", 1);
    refused.length = 0;
    const event = new Event("paste", { bubbles: true, cancelable: true });
    Object.defineProperty(event, "clipboardData", { value: { items: [{ type: "image/png" }], getData: () => "" } });
    view.contentDOM.dispatchEvent(event);
    expect(refused).toEqual(["image"]);
    expect(view.state.doc.toString()).toBe("ab");
  });

  // LATT-997 spec 1 and 15: the keys the LaTeX editor binds write their own
  // character, where it would pair a `$`, step over a `}` or drop a `{`.
  it("types the characters the LaTeX editor binds", () => {
    const cases: [string, number, string, string][] = [
      ["a ", 2, "$", "a $"],
      ["\\cite{key}", 9, "}", "\\cite{key}}"],
      ["\\cite{}", 6, "{", "\\cite{{}"],
    ];
    for (const [doc, point, key, expected] of cases) {
      const { view } = page(doc, point);
      keystroke(view, key);
      expect(view.state.doc.toString()).toBe(expected);
      expect(draftPoint(view.state)).toBe(point + 1);
    }
    const { view } = page("  one", 5);
    keystroke(view, "Enter", { shiftKey: true });
    expect(view.state.doc.toString()).toBe("  one\n  ");
  });

  // Spec 8 and 18: a refused key says why; a selection is not replaced.
  it("says why a delete or cut did nothing, and types past a selection", () => {
    const { view } = page("one two", 7);
    refused.length = 0;
    view.dispatch({ selection: { anchor: 0, head: 3 } });
    view.dispatch({ changes: { from: 0, to: 3 }, userEvent: "delete.selection" });
    view.dispatch({ changes: { from: 0, to: 3 }, userEvent: "delete.cut" });
    type(view, "!");
    expect(refused).toEqual(["delete", "cut"]);
    expect(view.state.doc.toString()).toBe("one two!");
  });

  // Spec 3, 8 and 17: every way into the history, and a cut, leave the text and the clipboard alone.
  it("refuses each history route and a cut, keeping the text and the clipboard", () => {
    const { view } = page("one two", 7);
    for (const route of HISTORY) {
      refused.length = 0;
      route(view);
      expect(refused).toEqual(["undo"]);
      expect(view.state.doc.toString()).toBe("one two");
    }
    refused.length = 0;
    expect(clipboard(view, "cut", "kept")).toBe("kept");
    expect(refused).toEqual(["cut"]);
    expect(view.state.doc.toString()).toBe("one two");
  });

  // Spec 14: the owner sees only finished text, and where it was written.
  it("sends a composition once, as an insertion at the writing point", async () => {
    const sent: PageEdit[] = [];
    const { view, outbox } = page("ab cd", 2, sent);
    compose(view, 5, 5, "zhong");
    compose(view, 5, 10, "中");
    expect(sent).toEqual([]);
    settleComposition(view);
    outbox.flush(view);
    expect(view.state.doc.toString()).toBe("ab中 cd");
    expect(sent).toEqual([{ source: "ab中 cd", base: "ab cd", at: 2, replaced: "" }]);
  });

  // Spec 14: a held key swaps the letter just typed for an accented one.
  it("lets a held key accent the letter just typed, and only that", () => {
    const sent: PageEdit[] = [];
    const { view } = page("caf.", 3, sent);
    type(view, "e");
    type(view, "é", 3, 4);
    expect(view.state.doc.toString()).toBe("café.");
    expect(sent.at(-1)).toEqual({ source: "café.", base: "cafe.", at: 4, replaced: "e" });
    type(view, "x", 0, 1);
    expect(view.state.doc.toString()).toBe("café.");
    // Typed over a selection of that very letter, another one is added, not swapped in.
    view.dispatch({ selection: { anchor: 3, head: 4 } });
    type(view, "x");
    expect(view.state.doc.toString()).toBe("caféx.");
    view.dispatch({ selection: { anchor: 4, head: 5 } });
    type(view, "y");
    expect(view.state.doc.toString()).toBe("caféxy.");
  });
});
