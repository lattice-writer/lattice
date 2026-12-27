import { describe, expect, it } from "vitest";
import {
  agentGitWorkspacePath,
  LATTICE_AGENT_COMPILE_RESULT,
  LATTICE_PROJECT_HISTORY,
  normalizeSynaraOrigin,
  parseAgentProjectHistorySnapshot,
  parseAgentCompileResultMessage,
  synaraFrameUrl,
  synaraLinkedFile,
  synaraProjectRelativeFilePath,
} from "./synara-runtime";

describe("Synara runtime URLs", () => {
  it("accepts only strict, redacted compile result relays", () => {
    const message = { type: LATTICE_AGENT_COMPILE_RESULT, version: 1, threadId: "t", turnId: "u",
      checkpointRef: "refs/lattice/checkpoints/u", compiledAt: "2026-08-14T10:00:00Z",
      success: true, durationMs: 120, rootDocument: "main.tex", diagnostics: { errors: 0, warnings: 2 } };
    expect(parseAgentCompileResultMessage(message)).toEqual(message);
    expect(parseAgentCompileResultMessage({ ...message, rootDocument: "sections\\main.tex" }))
      .toEqual({ ...message, rootDocument: "sections/main.tex" });
    for (const override of [
      { workspaceRoot: "/secret" },
      { diagnostics: { errors: 0, warnings: 0, buildLog: "secret" } },
      { durationMs: -1 },
      ...["/secret/main.tex", "../secret.tex", "sections//main.tex", "./main.tex", "file:main.tex"]
        .map((rootDocument) => ({ rootDocument })),
      { turnId: `turn\0other` },
      { threadId: "x".repeat(513) },
      { compiledAt: "2026-02-30T00:00:00.000Z" },
    ]) expect(parseAgentCompileResultMessage({ ...message, ...override })).toBeNull();
  });

  it("maps Git workspace tabs to embedded routes and normalizes an origin without paths or credentials", () => {
    expect(agentGitWorkspacePath("changes")).toBe("/source-control");
    expect(agentGitWorkspacePath("pull-requests")).toBe("/pull-requests/");
    expect(normalizeSynaraOrigin("http://127.0.0.1:4567/chat?token=nope")).toBe("http://127.0.0.1:4567");
    expect(normalizeSynaraOrigin("file:///tmp/synara")).toBeNull();
  });

  it("keeps the runtime credential in the fragment", () => {
    const url = new URL(synaraFrameUrl({
      origin: "http://127.0.0.1:4567", workspaceRoot: "/Users/me/Research paper", theme: "dark", locale: "zh-CN",
      surface: "drawer", hostOrigin: "http://localhost:1420", authToken: "secret token",
    }));
    expect(url.searchParams.get("workspaceRoot")).toBe("/Users/me/Research paper");
    expect(url.searchParams.get("embed")).toBe("1");
    expect(url.searchParams.get("locale")).toBe("zh-CN");
    expect(url.searchParams.get("surface")).toBe("drawer");
    expect(url.searchParams.has("token")).toBe(false);
    expect(new URLSearchParams(url.hash.slice(1)).get("lattice-auth")).toBe("secret token");
  });

  it("maps encoded absolute Agent file links back into the active project and rejects links outside it", () => {
    const root = "/Users/example/Documents/research/Example Project";
    expect(synaraProjectRelativeFilePath(
      "/Users/example/Documents/research/Example%20Project/notes/vision-distillation.md",
      root,
    )).toBe("notes/vision-distillation.md");
    expect(synaraProjectRelativeFilePath("notes/vision-distillation.md", root))
      .toBe("notes/vision-distillation.md");
    expect(synaraProjectRelativeFilePath("/Users/example/Documents/other.md", root)).toBeNull();
    expect(synaraProjectRelativeFilePath("notes/../../other.md", root)).toBeNull();
    expect(synaraProjectRelativeFilePath("https://example.com/notes.md", root)).toBeNull();
    expect(synaraProjectRelativeFilePath("/Users/example/Documents/research/Example Project 2/a.md", root))
      .toBeNull();
  });

  it("accepts only complete Agent checkpoint history snapshots", () => {
    const snapshot = {
      type: LATTICE_PROJECT_HISTORY,
      activeThreadId: "thread-1",
      entries: [{
        id: "agent:thread-1:turn-1",
        label: "Agent revised the introduction",
        timestamp: "2026-07-29T12:00:00Z",
        threadId: "thread-1",
        threadTitle: "Revise introduction",
        turnId: "turn-1",
        turnCount: 1,
        checkpointRef: "refs/lattice/checkpoints/one",
        files: [{ path: "main.tex", kind: "modified", additions: 4, deletions: 2 }],
      }],
    };

    expect(parseAgentProjectHistorySnapshot(snapshot)).toEqual(snapshot);
    const [entry] = snapshot.entries;
    const invalidEntries = [
      { turnCount: -1 },
      { threadId: "thread\0other" },
      { timestamp: "2026-02-30T12:00:00Z" },
      ...["../outside.tex", "/tmp/main.tex", "C:/private/main.tex", "file:main.tex", "notes\\main.tex"]
        .map((path) => ({ files: [{ ...entry.files[0], path }] })),
    ];
    for (const override of invalidEntries) {
      expect(parseAgentProjectHistorySnapshot({ ...snapshot, entries: [{ ...entry, ...override }] })).toBeNull();
    }
  });
});

// The ask: every file link the Agent posts reaches the app, at its line.
describe("a file link from the Agent", () => {
  const root = "/Users/example/Documents/ProjectA/Manuscript";
  it("keeps files outside the project as absolute paths, spaces and all", () => {
    expect(synaraLinkedFile({
      filePath: "/Users/example/Documents/ProjectA/Robo-Pi%20Section%203%20Heading%20Preview.pdf",
    }, root)).toEqual({
      path: "/Users/example/Documents/ProjectA/Robo-Pi Section 3 Heading Preview.pdf", line: null,
    });
    expect(synaraLinkedFile({ filePath: "file:///tmp/%E4%B8%AD%E6%9C%9F-v4.docx" }, root))
      .toEqual({ path: "/tmp/中期-v4.docx", line: null });
    // Named from the Agent's folder above the project.
    expect(synaraLinkedFile({ filePath: "../notes.docx" }, root, "/Users/example/Documents/ProjectA/notes.docx"))
      .toEqual({ path: "/Users/example/Documents/ProjectA/notes.docx", line: null });
  });
  it("gives project files their place in the project and the line the link named", () => {
    expect(synaraLinkedFile({ filePath: `${root}/sections/intro.tex`, line: 24, column: 3 }, root))
      .toEqual({ path: "sections/intro.tex", line: 24 });
    expect(synaraLinkedFile({ filePath: "./main.tex:24:3" }, root)).toEqual({ path: "main.tex", line: 24 });
    expect(synaraLinkedFile({ filePath: "main.tex#L7" }, root)).toEqual({ path: "main.tex", line: 7 });
    expect(synaraLinkedFile({ filePath: "main.tex", line: 0 }, root)).toEqual({ path: "main.tex", line: null });
    expect(synaraLinkedFile({ filePath: "  " }, root)).toBeNull();
  });
});
