import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it, vi } from "vitest";

import { hostExternalChange } from "../host-change";
import { draftPage } from "./draft-page";

const views: EditorView[] = [];
afterEach(() => {
  for (const view of views.splice(0)) view.destroy();
  vi.useRealTimers();
});

/** A page as the island wires it, with every message to the owner in the order sent. */
function island(doc: string, point: number) {
  const sent: [string, unknown?][] = [];
  const page = draftPage((type, payload) => sent.push(payload === undefined ? [type] : [type, payload]), (edit) => sent.push(["md:change", edit]));
  let last = doc;
  const view = new EditorView({
    parent: document.body,
    state: EditorState.create({
      doc,
      selection: { anchor: point },
      extensions: [
        page.extension,
        EditorView.updateListener.of((update) => {
          if (!update.docChanged) return;
          const next = update.state.doc.toString();
          if (!update.transactions.some((tr) => tr.annotation(hostExternalChange))) page.changed(next, last);
          last = next;
          page.updated(update);
        }),
      ],
    }),
  });
  views.push(view);
  page.attach(view);
  page.set({ point, source: doc });
  return { page, view, sent };
}

const composition = (view: EditorView, type: "compositionstart" | "compositionend") =>
  view.contentDOM.dispatchEvent(new CompositionEvent(type, { bubbles: true }));

function compose(view: EditorView, from: number, to: number, insert: string) {
  view.dispatch({ changes: { from, to, insert }, selection: { anchor: from + insert.length }, userEvent: "input.type.compose" });
}

function type(view: EditorView, text: string) {
  const { from, to } = view.state.selection.main;
  const fallback = () => view.state.update({ changes: { from, to, insert: text } });
  view.state.facet(EditorView.inputHandler).some((handle) => handle(view, from, to, text, fallback));
}

describe("a drafting page's messages", () => {
  // LATT-997 spec 12 and 14: the owner has the chosen text before it hears the composition is over.
  it("sends a composition's text, once, before saying it is over", () => {
    vi.useFakeTimers();
    const { view, sent } = island("ab cd", 2);
    // Begun with a selection elsewhere: written at the point, the selection left.
    view.dispatch({ selection: { anchor: 3, head: 5 } });
    composition(view, "compositionstart");
    const { from, to } = view.state.selection.main;
    expect([from, to]).toEqual([2, 2]);
    compose(view, 2, 2, "zhong");
    composition(view, "compositionend");
    // WebKit's last change is read after the event, as CodeMirror's input handlers hear it.
    const fallback = () => view.state.update({ changes: { from: 2, to: 7, insert: "中" } });
    expect(view.state.facet(EditorView.inputHandler).some((handle) => handle(view, 2, 7, "中", fallback))).toBe(true);
    vi.runAllTimers();
    expect(view.state.doc.toString()).toBe("ab中 cd");
    expect(sent).toEqual([
      ["tex:draft-composing", { composing: true }],
      ["md:change", { source: "ab中 cd", base: "ab cd", at: 2, replaced: "" }],
      ["tex:draft-composing", { composing: false }],
    ]);
  });

  // Spec 13: hidden or closed mid-composition, what is chosen goes over before the page says it has flushed.
  it("hands over an unfinished composition when the owner asks it to flush", () => {
    const { page, view, sent } = island("ab cd", 2);
    composition(view, "compositionstart");
    compose(view, 2, 2, "中");
    sent.length = 0;
    page.flush();
    expect(sent).toEqual([
      ["md:change", { source: "ab中 cd", base: "ab cd", at: 2, replaced: "" }],
      ["tex:draft-composing", { composing: false }],
      ["doc:flushed"],
    ]);
  });

  // Spec 12, 14 and 21: text from outside mid-composition, then the owner refusing an edit and resending its own.
  it("writes at the point as it moves under outside changes", () => {
    vi.useFakeTimers();
    const { page, view, sent } = island("ab cd", 2);
    const outside = (from: number, to: number, insert: string) =>
      view.dispatch({ changes: { from, to, insert }, annotations: hostExternalChange.of(true) });
    composition(view, "compositionstart");
    compose(view, 2, 2, "ni");
    outside(0, 0, "Co. ");
    compose(view, 6, 8, "你");
    composition(view, "compositionend");
    vi.runAllTimers();
    expect(sent.filter(([type]) => type === "md:change")).toEqual([
      ["md:change", { source: "Co. ab你 cd", base: "ab cd", at: 2, replaced: "" }],
    ]);
    // Refused: the owner's text comes back without the insertion, and its point after it.
    outside(6, 7, "");
    page.set({ point: 6, source: view.state.doc.toString() });
    view.dispatch({ selection: { anchor: 0 } });
    composition(view, "compositionstart");
    compose(view, view.state.selection.main.head, view.state.selection.main.head, "好");
    composition(view, "compositionend");
    vi.runAllTimers();
    expect(view.state.doc.toString()).toBe("Co. ab好 cd");
    expect(sent.at(-2)).toEqual(["md:change", { source: "Co. ab好 cd", base: "Co. ab cd", at: 6, replaced: "" }]);
  });

  // LATT-997 spec 3 and 14: a point for text of the same length, but not the
  // page's, does not move the page's: not under a keystroke still on its way,
  // nor under a composition.
  it("keeps its point against a file that only matches in length", async () => {
    const { page, view, sent } = island("ab cd", 2);
    type(view, "x");
    // A co-author added a letter at the end before the owner had the keystroke.
    page.set({ point: 2, source: "ab cdY" });
    await Promise.resolve();
    type(view, "y");
    expect(view.state.doc.toString()).toBe("abxy cd");

    composition(view, "compositionstart");
    compose(view, 4, 4, "ni");
    // Two letters added at the start, not yet in the page.
    page.set({ point: 6, source: "YZabxy cd" });
    compose(view, 4, 6, "你");
    sent.length = 0;
    page.flush();
    expect(view.state.doc.toString()).toBe("abxy你 cd");
    expect(sent[0]).toEqual(["md:change", { source: "abxy你 cd", base: "abxy cd", at: 4, replaced: "" }]);
  });
});
