/* eslint-disable lingui/no-unlocalized-strings -- protocol fixtures */
import { describe, expect, it, vi } from "vitest";
import { executeAgentInterfaceToolRequest, parseAgentInterfaceToolRequest } from "./agent-interface-tools";

const envelope = (extra: Record<string, unknown>) => ({
  type: "synara:interface-tool-request", version: 1, id: "r1", expiresAt: Date.now() + 60_000, ...extra,
});

describe("the conversation's interface tools (LATT-152)", () => {
  it("reads a hide request and refuses an unknown tool", () => {
    const request = parseAgentInterfaceToolRequest(envelope({ tool: "interface_change", args: { hide: ["titlebar.git"] } }));
    expect(request?.args).toEqual({ hide: ["titlebar.git"] });
    expect(parseAgentInterfaceToolRequest(envelope({ tool: "write_file", args: {} }))).toBeNull();
    expect(parseAgentInterfaceToolRequest(envelope({ tool: "interface_map" }))?.args).toEqual({});
  });

  it("hands the call to the window and returns what it answered", async () => {
    const request = parseAgentInterfaceToolRequest(envelope({ tool: "interface_change", args: { hide: ["titlebar.git"] } }))!;
    const host = vi.fn().mockResolvedValue({ changed: true });
    expect(await executeAgentInterfaceToolRequest(request, host)).toMatchObject({ ok: true, result: { changed: true } });
    expect(host).toHaveBeenCalledWith("interface_change", { hide: ["titlebar.git"] });
  });

  it("answers a refusal with its reason, and a host with no interface config as unavailable", async () => {
    const request = parseAgentInterfaceToolRequest(envelope({ tool: "interface_change", args: { hide: ["way.settings"] } }))!;
    const refused = await executeAgentInterfaceToolRequest(request, async () => { throw new Error("way.settings is protected"); });
    expect(refused).toMatchObject({ ok: false, error: { code: "interface_tool_refused", message: "way.settings is protected" } });
    expect(await executeAgentInterfaceToolRequest(request, null)).toMatchObject({ ok: false, error: { code: "interface_unavailable" } });
  });
});
