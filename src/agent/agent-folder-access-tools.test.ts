import { invoke } from "@tauri-apps/api/core";
import { afterEach, describe, expect, it, vi } from "vitest";
import {
  executeAgentFolderAccessToolRequest,
  FOLDER_ACCESS_WAIT_MS,
  parseAgentFolderAccessToolRequest,
  type AgentFolderAccessToolRequest,
} from "./agent-folder-access-tools";
import { parseAgentFigureToolRequest } from "./agent-figure-tools";
import { parseAgentPresentationToolRequest, SYNARA_PRESENTATION_TOOL_REQUEST } from "./agent-presentation-tools";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

const ZOTERO = "/Users/ada/Zotero/storage/XZNA6DVR";
const NOW = 1_000_000;

const request = (overrides: Partial<AgentFolderAccessToolRequest> = {}): AgentFolderAccessToolRequest => ({
  type: SYNARA_PRESENTATION_TOOL_REQUEST,
  version: 1,
  id: "folder-1",
  action: "request_folder_access",
  args: { path: `${ZOTERO}/paper.pdf`, reason: " Read the method section. " },
  expiresAt: NOW + 75_000,
  ...overrides,
});

afterEach(() => vi.mocked(invoke).mockReset());

describe("agent folder access", () => {
  it("takes the presentation channel's request_folder_access action, which the previews leave alone", () => {
    expect(parseAgentFolderAccessToolRequest(request())).toEqual(request());
    expect(parseAgentPresentationToolRequest(request())).toBeNull();
    expect(parseAgentFigureToolRequest(request())).toBeNull();
    expect(parseAgentFolderAccessToolRequest({ ...request(), action: "preview_figure" })).toBeNull();
    expect(parseAgentFolderAccessToolRequest(request({ args: { path: ZOTERO, reason: "" } }))).toBeNull();
    expect(parseAgentFolderAccessToolRequest(request({ args: { path: "", reason: "r" } }))).toBeNull();
    expect(parseAgentFolderAccessToolRequest({ ...request(), args: { path: ZOTERO, reason: "r", write: true } })).toBeNull();
  });

  it("asks the app, waiting at most under the provider's tool timeout, and passes its answer on", async () => {
    const answer = { decision: "always", folder: ZOTERO, message: "Allowed.", readableFolders: [ZOTERO] };
    vi.mocked(invoke).mockResolvedValue(answer);
    const result = await executeAgentFolderAccessToolRequest(request(), "/Users/ada/paper", () => NOW);
    expect(invoke).toHaveBeenCalledWith("request_agent_folder_access", {
      projectRoot: "/Users/ada/paper",
      path: `${ZOTERO}/paper.pdf`,
      reason: "Read the method section.",
      waitMs: FOLDER_ACCESS_WAIT_MS,
    });
    expect(result).toMatchObject({ ok: true, id: "folder-1", result: answer });
  });

  it("waits less when the request's own deadline is near", async () => {
    vi.mocked(invoke).mockResolvedValue({ decision: "pending", folder: ZOTERO, message: "Waiting." });
    await executeAgentFolderAccessToolRequest(request({ expiresAt: NOW + 20_000 }), "/p", () => NOW);
    expect(vi.mocked(invoke).mock.calls[0]?.[1]).toMatchObject({ waitMs: 15_000 });
  });

  it("fails without a project, past its deadline, where the app can't ask, and on a malformed answer", async () => {
    const failure = async (run: Promise<{ ok: boolean; error?: { code: string } }>) => (await run).error?.code;
    expect(await failure(executeAgentFolderAccessToolRequest(request(), null, () => NOW))).toBe("folder_access_unavailable");
    expect(await failure(executeAgentFolderAccessToolRequest(request({ expiresAt: NOW }), "/p", () => NOW))).toBe("folder_access_expired");
    vi.mocked(invoke).mockRejectedValueOnce("unknown command request_agent_folder_access");
    expect(await failure(executeAgentFolderAccessToolRequest(request(), "/p", () => NOW))).toBe("folder_access_unavailable");
    vi.mocked(invoke).mockResolvedValueOnce({ decision: "maybe", folder: ZOTERO, message: "" });
    expect(await failure(executeAgentFolderAccessToolRequest(request(), "/p", () => NOW))).toBe("folder_access_invalid_result");
  });
});
