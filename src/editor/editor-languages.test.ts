import { EditorState } from "@codemirror/state";
import { highlightingFor, syntaxTree } from "@codemirror/language";
import { tags } from "@lezer/highlight";
import { EditorView } from "@codemirror/view";
import { describe, expect, it, vi } from "vitest";
const openUrl = vi.hoisted(() => vi.fn(async (_url: string) => undefined));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl }));

import {
  immediateTextLanguageExtensions,
  loadTextLanguageExtensions,
} from "./editor-languages";

describe("editor languages", () => {
  it("parses and theme-highlights Markdown", async () => {
    const extensions = await loadTextLanguageExtensions("notes.md");
    const state = EditorState.create({
      doc: "# Opening\n\n**Result**\n",
      extensions,
    });

    expect(syntaxTree(state).toString()).toContain("ATXHeading1");
    expect(highlightingFor(state, [tags.heading])).toEqual(expect.any(String));
    expect(immediateTextLanguageExtensions("another.md")).toBe(extensions);
  });

  it("opens a web link on Mod-click in Markdown source, and leaves a plain click and project links alone", async () => {
    const doc = "See [paper](https://arxiv.org/abs/2401.00001) and [note](./a.md)\n";
    const view = new EditorView({ doc, extensions: await loadTextLanguageExtensions("notes.md") });
    try {
      const click = (at: number, init: MouseEventInit) => {
        view.posAtCoords = () => at;
        const event = new MouseEvent("mousedown", { bubbles: true, cancelable: true, ...init });
        view.contentDOM.dispatchEvent(event);
        return event;
      };
      click(doc.indexOf("arxiv"), {});
      expect(openUrl).not.toHaveBeenCalled();
      expect(click(doc.indexOf("arxiv"), { metaKey: true }).defaultPrevented).toBe(true);
      expect(openUrl).toHaveBeenCalledWith("https://arxiv.org/abs/2401.00001");
      click(doc.indexOf("./a.md"), { metaKey: true });
      expect(openUrl).toHaveBeenCalledTimes(1);
    } finally {
      view.destroy();
    }
  });
});
