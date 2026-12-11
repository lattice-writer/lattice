/**
 * The conversation's interface tools (`interface_map`, `interface_change`,
 * `interface_undo`, `interface_reset`): the runtime relays each call here
 * as `synara:interface-tool-request` and Lattice answers with
 * `lattice:interface-tool-result`.
 *
 * Only the native Mac app keeps an interface config, so the page hands the
 * call to the window (`interface_tool`, `agent/surface/interface.rs`), which
 * checks it against the interface map and applies it as the Agent, and the
 * answer is what that returns. A host with no interface config answers
 * `interface_unavailable`.
 */
/* eslint-disable lingui/no-unlocalized-strings -- model input and protocol, not interface copy */

import { isRecord, toMessage } from "../app-utils";
import { parseToolEnvelope } from "./agent-protocol";

const SYNARA_INTERFACE_TOOL_REQUEST = "synara:interface-tool-request";
const LATTICE_INTERFACE_TOOL_RESULT = "lattice:interface-tool-result";

const INTERFACE_TOOLS = [
  "interface_map",
  "interface_change",
  "interface_undo",
  "interface_reset",
  "panel_create",
  "panel_update",
  "panel_remove",
] as const;
type InterfaceToolName = (typeof INTERFACE_TOOLS)[number];

export type AgentInterfaceToolRequest = {
  type: typeof SYNARA_INTERFACE_TOOL_REQUEST;
  version: 1;
  id: string;
  expiresAt: number;
  tool: InterfaceToolName;
  args: Record<string, unknown>;
};

export type AgentInterfaceToolResult =
  | { type: typeof LATTICE_INTERFACE_TOOL_RESULT; version: 1; id: string; ok: true; result: unknown }
  | { type: typeof LATTICE_INTERFACE_TOOL_RESULT; version: 1; id: string; ok: false; error: { code: string; message: string } };

/** What the host does with a call: run it on the window's interface, or none when it keeps none. */
export type InterfaceToolHost = (tool: InterfaceToolName, args: Record<string, unknown>) => Promise<unknown>;

export function parseAgentInterfaceToolRequest(value: unknown): AgentInterfaceToolRequest | null {
  const request = parseToolEnvelope(value, SYNARA_INTERFACE_TOOL_REQUEST, ["tool", "args"]);
  if (!request || !INTERFACE_TOOLS.includes(request.tool as InterfaceToolName)) return null;
  if (request.args === undefined || request.args === null) return { ...request, args: {} } as AgentInterfaceToolRequest;
  return isRecord(request.args) ? (request as AgentInterfaceToolRequest) : null;
}

export async function executeAgentInterfaceToolRequest(
  request: AgentInterfaceToolRequest,
  host: InterfaceToolHost | null,
): Promise<AgentInterfaceToolResult> {
  const fail = (code: string, message: string): AgentInterfaceToolResult => ({
    type: LATTICE_INTERFACE_TOOL_RESULT, version: 1, id: request.id, ok: false,
    error: { code, message: message.slice(0, 2_000) },
  });
  if (request.expiresAt <= Date.now()) return fail("interface_tool_expired", "The interface request expired before execution.");
  if (!host) return fail("interface_unavailable", "This Lattice window keeps no interface config.");
  try {
    const result = await host(request.tool, request.args);
    return { type: LATTICE_INTERFACE_TOOL_RESULT, version: 1, id: request.id, ok: true, result };
  } catch (error) {
    // A refused change reads as its reason, which the model corrects its next call from.
    return fail("interface_tool_refused", toMessage(error));
  }
}
