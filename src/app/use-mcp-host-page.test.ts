import { renderHook } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { useMcpHostPage, type McpHostPageInput } from "./use-mcp-host-page";

const host = vi.hoisted(() => ({
  ask: (_: unknown) => {},
  invoke: vi.fn(() => Promise.resolve()),
}));
vi.mock("@tauri-apps/api/core", async (importOriginal) => ({ ...await importOriginal<object>(), invoke: host.invoke }));
vi.mock("./window-events", () => ({
  listenInThisWindow: (_: string, handler: (event: unknown) => void) => {
    host.ask = handler;
    return Promise.resolve(() => {});
  },
}));

describe("useMcpHostPage", () => {
  it("names an undefined command in the build it reports to a connected program", async () => {
    const log = "./main.tex:4: Undefined control sequence.\nl.4 Neural machine translation systems \\cietp\n                {luong2015effective}.";
    const diagnostics = [{ level: "error", message: "Undefined control sequence.", file: "main.tex", line: 4 }];
    renderHook(() => useMcpHostPage({
      root: "/work/paper",
      activeFile: "main.tex",
      activePaper: null,
      editorPositionRef: { current: null },
      selection: "",
      selectionSource: null,
      selectionLines: null,
      hostContextRef: { current: null },
      pdfPage: 1,
      pdfPageCount: null,
      sourceRef: { current: "" },
      build: { build: { log, diagnostics, rootDocument: "main.tex" }, building: false, outcome: null },
      documents: { tabs: [], activeTab: null, asset: null, open: () => Promise.resolve() },
    } as unknown as McpHostPageInput));

    host.ask({ payload: { id: "1", kind: "state", payload: null } });

    await vi.waitFor(() => expect(host.invoke).toHaveBeenCalledWith("mcp_host_reply", expect.objectContaining({
      result: expect.objectContaining({
        build: expect.objectContaining({
          diagnostics: [expect.objectContaining({ message: "Undefined control sequence. Unknown command \\cietp." })],
        }),
      }),
    })), { timeout: 4_000 });
  });
});
