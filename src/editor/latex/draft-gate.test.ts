import { deleteCharBackward, deleteLine, undo } from "@codemirror/commands";
import { EditorSelection, EditorState, Annotation, type Extension } from "@codemirror/state";
import { EditorView, runScopeHandlers } from "@codemirror/view";
import { afterEach, describe, expect, it, vi } from "vitest";

// The host's mark on outside values, which the gate lets through.
const outside = Annotation.define<boolean>();
vi.mock("../codemirror-host", () => ({ isHostChange: (tr: import("@codemirror/state").Transaction) => Boolean(tr.annotation(outside)) }));

import { draftGate, draftOutbox, draftPoint, setDraft, settleComposition, type PageEdit } from "./draft-gate";
import { latex } from "./latex-language";
import { latexVisual } from "./visual/latex-visual";

const views: EditorView[] = [];
afterEach(() => { for (const view of views.splice(0)) view.destroy(); });

const refused: string[] = [];
function page(doc: string, point: number, sent: PageEdit[] = [], extra: Extension[] = []) {
  const outbox = draftOutbox((edit) => sent.push(edit));
  let last = doc;
  const view = new EditorView({
    parent: document.body,
    state: EditorState.create({
      doc,
      selection: { anchor: point },
      extensions: [
        draftGate({ refused: (kind) => refused.push(kind), composing: () => {} }),
        latex(),
        latexVisual({ data: () => ({ citationKeys: [], citations: [], references: [], unusedLabels: [], unusedCitations: [], localMacros: [], graphicsRoots: [], projectPaths: [], spellingWords: [] }), loadImage: async () => null, open: () => {}, readFile: async () => "" }),
        EditorView.updateListener.of((update) => {
          if (!update.docChanged) return;
          const next = update.state.doc.toString();
          if (!update.transactions.some((tr) => tr.annotation(outside))) outbox.change(update.view, next, last);
          last = next;
        }),
        ...extra,
      ],
    }),
  });
  views.push(view);
  view.dispatch(setDraft(point));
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

const press = (view: EditorView, key: string) => runScopeHandlers(view, new KeyboardEvent("keydown", { key }), "editor");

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
        const action = next(10);
        if (action === 0) view.dispatch({ selection: EditorSelection.range(from, to) });
        else if (action === 1) { type(view, word); before += word; }
        else if (action === 2) {
          press(view, "Enter");
          before += `\n${/^[ \t]*/.exec(before.slice(before.lastIndexOf("\n") + 1))![0]}`;
        } else if (action === 3) {
          // A composition anywhere, committed: its text ends up at the point.
          compose(view, from, from, "ni");
          compose(view, from, from + 2, "你");
          settleComposition(view);
          before += "你";
        } else if (action === 4) view.dispatch({ changes: { from, to }, userEvent: "delete.backward" });
        else if (action === 5) view.dispatch({ changes: { from, to, insert: word }, userEvent: next(2) ? "input.complete" : "input.paste" });
        else if (action === 6) view.dispatch({ changes: { from, to, insert: word } });
        else if (action === 7) view.dispatch({ changes: { from, to }, userEvent: "delete.cut" });
        else if (action === 8) { deleteCharBackward(view); deleteLine(view); undo(view); }
        else {
          // A collaborator or the Agent, at any place outside the point.
          const at = next(before.length + after.length + 1);
          view.dispatch({ changes: { from: at, insert: word }, annotations: outside.of(true) });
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
    expect(view.state.doc.toString()).toBe("caféx.");
  });
});
