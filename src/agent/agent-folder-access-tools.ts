/* eslint-disable lingui/no-unlocalized-strings -- Protocol field names and Agent diagnostics are never rendered by Lattice UI. */

// The fork's `request_folder_access` asks whether the Agent may read a folder
// outside the project. It comes over the presentation channel with the action
// `request_folder_access`, and the native app asks the writer in its own
// dialog (`agent/surface/read_folders.rs`): Allow once, Always allow for this
// project, or Don't allow. The app answers "pending" before the provider's own
// tool timeout and keeps the question open, so the Agent asks again for the
// answer. The Tauri app has no such dialog, and the request fails there.

import { invoke } from "@tauri-apps/api/core";
import { isRecord, toMessage } from "../app-utils";
import { hasOnlyKeys, parseToolEnvelope, runAgentTool, toolError, type AgentToolResult } from "./agent-protocol";
import { LATTICE_PRESENTATION_TOOL_RESULT, SYNARA_PRESENTATION_TOOL_REQUEST } from "./agent-presentation-tools";

const MAX_PATH_LENGTH = 4_096;
const MAX_REASON_LENGTH = 500;
/**
 * The longest the app waits for the writer before it answers "pending":
 * under Codex's 60-second tool timeout, with room for the relay.
 */
export const FOLDER_ACCESS_WAIT_MS = 45_000;

export type AgentFolderAccessToolRequest = {
  type: typeof SYNARA_PRESENTATION_TOOL_REQUEST;
  version: 1;
  id: string;
  action: "request_folder_access";
  args: { path: string; reason: string };
  expiresAt: number;
};

export type FolderAccessDecision = "once" | "always" | "denied" | "pending";

/** What the native app answers (`agent/surface/read_folders.rs`). */
export type FolderAccessAnswer = {
  decision: FolderAccessDecision;
  folder: string;
  message: string;
  readableFolders?: string[];
};

export type AgentFolderAccessToolResult = AgentToolResult<typeof LATTICE_PRESENTATION_TOOL_RESULT, FolderAccessAnswer>;

const DECISIONS: readonly string[] = ["once", "always", "denied", "pending"];

export function parseAgentFolderAccessToolRequest(value: unknown): AgentFolderAccessToolRequest | null {
  const request = parseToolEnvelope(value, SYNARA_PRESENTATION_TOOL_REQUEST, ["action", "args"]);
  if (!request || request.action !== "request_folder_access") return null;
  const { args } = request;
  if (!isRecord(args) || !hasOnlyKeys(args, ["path", "reason"])) return null;
  if (typeof args.path !== "string" || !args.path.trim() || args.path.length > MAX_PATH_LENGTH) return null;
  if (typeof args.reason !== "string" || !args.reason.trim() || args.reason.length > MAX_REASON_LENGTH) return null;
  return request as AgentFolderAccessToolRequest;
}

function parseAnswer(value: unknown): FolderAccessAnswer {
  if (
    !isRecord(value)
    || !DECISIONS.includes(String(value.decision))
    || typeof value.folder !== "string"
    || typeof value.message !== "string"
    || (value.readableFolders !== undefined
      && (!Array.isArray(value.readableFolders) || !value.readableFolders.every((folder) => typeof folder === "string")))
  ) {
    throw toolError("Lattice answered the folder question in a form the Agent can't read.", "folder_access_invalid_result");
  }
  return value as FolderAccessAnswer;
}

export function executeAgentFolderAccessToolRequest(
  request: AgentFolderAccessToolRequest,
  projectRoot: string | null,
  now: () => number = Date.now,
): Promise<AgentFolderAccessToolResult> {
  return runAgentTool(LATTICE_PRESENTATION_TOOL_RESULT, request.id, "folder_access_failed", async () => {
    if (request.expiresAt <= now()) throw toolError("The folder access request expired before Lattice could ask.", "folder_access_expired");
    if (!projectRoot) throw toolError("No Lattice project is open.", "folder_access_unavailable");
    // Answer well inside the request's own deadline, and the provider's.
    const waitMs = Math.max(0, Math.min(FOLDER_ACCESS_WAIT_MS, request.expiresAt - now() - 5_000));
    const answer = await invoke<unknown>("request_agent_folder_access", {
      projectRoot,
      path: request.args.path,
      reason: request.args.reason.trim(),
      waitMs,
    }).catch((reason: unknown) => {
      throw toolError(toMessage(reason), "folder_access_unavailable");
    });
    return parseAnswer(answer);
  });
}
