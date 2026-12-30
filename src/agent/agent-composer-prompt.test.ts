import { describe, expect, it } from "vitest";
import { activateAppLocale } from "../i18n";
import { annotationsComposerPrompt, openSlideComposerPrompt, parseAgentComposerPromptResult } from "./agent-composer-prompt";

const ROOT = "/tmp/talk";

describe("openSlideComposerPrompt", () => {
  it("sends Apply comments for the deck, and only drafts a new deck or an empty question", () => {
    expect(openSlideComposerPrompt({ kind: "apply-comments", deckPath: "slides/talk/index.tsx" }, ROOT)).toEqual({
      type: "lattice:composer-prompt", version: 1, requestId: expect.any(String), workspaceRoot: ROOT,
      text: "Apply the pending comments in slides/talk/index.tsx.", mode: "send",
    });
    expect(openSlideComposerPrompt({ kind: "draft-deck", deckPath: null }, ROOT)).toMatchObject({
      text: "Create a presentation about ", mode: "draft",
    });
    expect(openSlideComposerPrompt({ kind: "open", deckPath: "slides/talk/index.tsx" }, ROOT)).toMatchObject({ text: "", mode: "draft" });
  });

  it("gives every request its own id", () => {
    const request = { kind: "open", deckPath: null } as const;
    expect(openSlideComposerPrompt(request, ROOT).requestId).not.toBe(openSlideComposerPrompt(request, ROOT).requestId);
  });
});

describe("annotationsComposerPrompt", () => {
  // The captain's ask: a note on a picture or HTML block sends 「按批注 N 改」 and nothing else, plus their own later words.
  it("sends the notes' numbers, then what the writer added since", async () => {
    expect(annotationsComposerPrompt({ annotations: [2], words: [] }, ROOT)).toMatchObject({ text: "Revise from annotation 2", mode: "send", workspaceRoot: ROOT });
    await activateAppLocale("zh-CN");
    try {
      expect(annotationsComposerPrompt({ annotations: [1, 3], words: ["只放大横轴的"] }, ROOT).text).toBe("按批注 1、3 改\n只放大横轴的");
    } finally {
      await activateAppLocale("en");
    }
  });
});

describe("parseAgentComposerPromptResult", () => {
  const result = (fields: Record<string, unknown>) => ({ type: "synara:composer-prompt-result", version: 1, requestId: "r-1", ...fields });

  it("reads an outcome and an error the host acts on", () => {
    expect(parseAgentComposerPromptResult(result({ ok: true, outcome: "queued", threadId: "thread-1" })))
      .toEqual({ requestId: "r-1", ok: true, outcome: "queued", threadId: "thread-1" });
    expect(parseAgentComposerPromptResult(result({ ok: false, error: { code: "awaiting-input", message: "Answer first." } })))
      .toEqual({ requestId: "r-1", ok: false, error: { code: "awaiting-input", message: "Answer first." } });
  });

  it("drops unknown outcomes and codes, and rejects other messages", () => {
    expect(parseAgentComposerPromptResult(result({ ok: false, outcome: "exploded", error: { code: "mystery", message: "?" } })))
      .toEqual({ requestId: "r-1", ok: false });
    expect(parseAgentComposerPromptResult(result({ ok: "yes" }))).toBeNull();
    expect(parseAgentComposerPromptResult(result({ ok: true, requestId: "" }))).toBeNull();
    expect(parseAgentComposerPromptResult(result({ ok: true, version: 2 }))).toBeNull();
    expect(parseAgentComposerPromptResult({ type: "lattice:composer-prompt", version: 1, requestId: "r-1", ok: true })).toBeNull();
  });
});
