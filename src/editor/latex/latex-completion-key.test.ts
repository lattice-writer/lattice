import { completionStatus } from "@codemirror/autocomplete";
import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { fireEvent } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { latexEditorExtensions } from "./latex-editor";

// CodeMirror picks a binding's `mac` key by the platform it reads as it loads.
vi.hoisted(() => Object.defineProperty(navigator, "platform", { configurable: true, value: "MacIntel" }));

let view: EditorView | null = null;
afterEach(() => view?.destroy());

describe("LaTeX completion key on a Mac", () => {
  it("opens the list on Option+Escape, which Ctrl+Space cannot reach on a stock Mac", async () => {
    const live = { localMacros: [{ label: "\\sectionmacro", type: "keyword" as const, detail: "project" }] };
    view = new EditorView({
      parent: document.body,
      state: EditorState.create({
        doc: "\\se",
        selection: { anchor: 3 },
        extensions: latexEditorExtensions({
          live: { current: { ...live, citationKeys: [], labels: [] } },
          currentPath: "main.tex",
          spellcheck: false,
          completeOnTyping: false,
        } as unknown as Parameters<typeof latexEditorExtensions>[0]),
      }),
    });
    view.focus();
    fireEvent.keyDown(view.contentDOM, { key: "Escape", code: "Escape", keyCode: 27, altKey: true });
    await vi.waitFor(() => expect(completionStatus(view!.state)).toBe("active"));
  });
});
