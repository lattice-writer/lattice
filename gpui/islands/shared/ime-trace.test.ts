// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { LatticeHost } from "./host";
import { installImeTrace, TAIL_MS, traceCompositions, type TraceRecord } from "./ime-trace";

/** A list item three levels deep, empty, the caret in it: where Pinyin's commit doubled in the visual editor. */
const THIRD_LEVEL = '<div class="ProseMirror" contenteditable="true"><ul><li><p>甲</p><ul><li><p>乙</p>'
  + '<ul><li><p><br class="ProseMirror-trailingBreak"></p></li></ul></li></ul></li></ul></div>';

/** Microtasks enough for the observer's delivery and the trace's post. */
async function settleMicrotasks() {
  for (let turn = 0; turn < 5; turn += 1) await Promise.resolve();
}

function caretAt(node: Node, offset: number) {
  document.getSelection()!.collapse(node, offset);
}

function compose(target: Element, type: string, data: string) {
  target.dispatchEvent(new CompositionEvent(type, { bubbles: true, data }));
}

function input(target: Element, inputType: string, data: string, isComposing: boolean) {
  target.dispatchEvent(new InputEvent("input", { bubbles: true, inputType, data, isComposing }));
}

function withoutClock(records: TraceRecord[]) {
  return records.map(({ seq: _seq, at: _at, ...body }) => body);
}

beforeEach(() => {
  document.body.innerHTML = THIRD_LEVEL;
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
});

afterEach(() => {
  vi.useRealTimers();
  document.body.innerHTML = "";
});

describe("traceCompositions", () => {
  // The trace's goal: name, by lengths, offsets and node kinds, the page code
  // that replaces the marked text in a third-level list item. Its privacy
  // rule: never a character of the page's text.
  it("records a composition whose paragraph the page replaces, without a character", async () => {
    const posted: TraceRecord[] = [];
    const stop = traceCompositions(document, (records) => posted.push(...records));
    const root = document.querySelector(".ProseMirror")!;
    const paragraph = root.querySelectorAll("p")[2];
    const item = paragraph.parentElement!;

    caretAt(paragraph, 0);
    compose(root, "compositionstart", "");
    compose(root, "compositionupdate", "n");
    // The input method's marked text takes the empty paragraph's break.
    const marked = document.createTextNode("n");
    paragraph.replaceChild(marked, paragraph.firstChild!);
    caretAt(marked, 1);
    input(root, "insertCompositionText", "n", true);
    await settleMicrotasks();

    compose(root, "compositionupdate", "ni");
    marked.data = "ni";
    caretAt(marked, 2);
    input(root, "insertCompositionText", "ni", true);
    await settleMicrotasks();

    // The page draws the item's paragraph anew, the marked text copied in.
    const fresh = document.createElement("p");
    fresh.append("ni");
    item.replaceChild(fresh, paragraph);
    const freshText = fresh.firstChild as Text;
    caretAt(freshText, 2);
    await settleMicrotasks();

    // The commit lands in the copy.
    freshText.data = "你";
    caretAt(freshText, 1);
    compose(root, "compositionend", "你");
    input(root, "insertFromComposition", "你", false);
    vi.advanceTimersByTime(TAIL_MS);
    await settleMicrotasks();
    stop();

    const paragraphCaret = { node: { node: "p" }, offset: 0, position: 2 };
    const commitCaret = { node: { node: "#text", length: 1 }, offset: 1, position: 3 };
    expect(posted.map((record) => record.seq)).toEqual([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]);
    expect(withoutClock(posted)).toEqual([
      { event: "compositionstart", data: 0, caret: paragraphCaret },
      { event: "compositionupdate", data: 1, caret: paragraphCaret },
      {
        event: "childList",
        target: { node: "p", composing: true },
        depth: 7,
        removed: [{ node: "br", classes: ["ProseMirror-trailingBreak"] }],
        added: [{ node: "#text", length: 1, composing: true }],
        more: 0,
      },
      {
        event: "input",
        input: "insertCompositionText",
        data: 1,
        composing: true,
        caret: { node: { node: "#text", length: 1, composing: true }, offset: 1, position: 3 },
      },
      {
        event: "compositionupdate",
        data: 2,
        caret: { node: { node: "#text", length: 1, composing: true }, offset: 1, position: 3 },
      },
      { event: "characterData", target: { node: "#text", length: 2, composing: true }, depth: 8, old: 1 },
      {
        event: "input",
        input: "insertCompositionText",
        data: 2,
        composing: true,
        caret: { node: { node: "#text", length: 2, composing: true }, offset: 2, position: 4 },
      },
      {
        event: "childList",
        target: { node: "li" },
        depth: 6,
        removed: [{ node: "p", composing: true }],
        added: [{ node: "p" }],
        more: 0,
      },
      { event: "characterData", target: { node: "#text", length: 1 }, depth: 8, old: 2 },
      { event: "compositionend", data: 1, caret: commitCaret },
      { event: "input", input: "insertFromComposition", data: 1, composing: false, caret: commitCaret },
      { event: "settled", caret: commitCaret, kept: false },
    ]);
    expect(JSON.stringify(posted)).not.toMatch(/[甲乙你]|"ni?"/);
  });
});

describe("installImeTrace", () => {
  afterEach(() => {
    delete window.__latticeImeTrace;
    delete window.latticeHost;
  });

  function hostPosts() {
    const post = vi.fn();
    window.latticeHost = { post } as unknown as LatticeHost;
    return post;
  }

  async function composeOnce() {
    const root = document.querySelector(".ProseMirror")!;
    caretAt(root.querySelectorAll("p")[2], 0);
    compose(root, "compositionstart", "");
    await settleMicrotasks();
  }

  // The trace runs only where the host turns it on: Lattice Beta's own pages.
  it("posts nothing unless the host turned the trace on", async () => {
    const post = hostPosts();
    const stop = installImeTrace();
    await composeOnce();
    stop();
    expect(post).not.toHaveBeenCalled();
  });

  it("posts the records to the host as island:ime-trace when it is on", async () => {
    const post = hostPosts();
    window.__latticeImeTrace = true;
    const stop = installImeTrace();
    await composeOnce();
    stop();
    expect(post).toHaveBeenCalledWith("island:ime-trace", {
      records: [expect.objectContaining({ seq: 1, event: "compositionstart", data: 0 })],
    });
  });
});
