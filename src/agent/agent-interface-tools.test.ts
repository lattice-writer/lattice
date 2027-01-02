import { describe, expect, it, vi } from "vitest";
import { executeAgentInterfaceToolRequest, parseAgentInterfaceToolRequest } from "./agent-interface-tools";

const envelope = (extra: Record<string, unknown>) => ({
  type: "synara:interface-tool-request", version: 1, id: "r1", expiresAt: Date.now() + 60_000, ...extra,
});

describe("the conversation's interface tools (LATT-152)", () => {
  it("reads a hide request and refuses an unknown tool", () => {
    const request = parseAgentInterfaceToolRequest(envelope({ tool: "app_change", args: { build: "start" } }));
    expect(request?.args).toEqual({ build: "start" });
    expect(parseAgentInterfaceToolRequest(envelope({ tool: "write_file", args: {} }))).toBeNull();
    expect(parseAgentInterfaceToolRequest(envelope({ tool: "app_map" }))?.args).toEqual({});
  });

  it("hands the call to the window and returns what it answered", async () => {
    const request = parseAgentInterfaceToolRequest(envelope({ tool: "app_change", args: { build: "start" } }))!;
    const host = vi.fn().mockResolvedValue({ build: "running" });
    expect(await executeAgentInterfaceToolRequest(request, host)).toMatchObject({ ok: true, result: { build: "running" } });
    expect(host).toHaveBeenCalledWith("app_change", { build: "start" });
  });

  it("answers a refusal with its reason, and a host with no interface config as unavailable", async () => {
    const request = parseAgentInterfaceToolRequest(envelope({ tool: "app_change", args: { set: { "project.shellEscape": true } } }))!;
    const refused = await executeAgentInterfaceToolRequest(request, async () => { throw new Error("project.shellEscape: only the user changes it"); });
    expect(refused).toMatchObject({ ok: false, error: { code: "interface_tool_refused", message: "project.shellEscape: only the user changes it" } });
    expect(await executeAgentInterfaceToolRequest(request, null)).toMatchObject({ ok: false, error: { code: "interface_unavailable" } });
  });
});
