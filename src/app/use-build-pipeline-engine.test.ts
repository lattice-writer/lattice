import { act, cleanup, renderHook } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import type { ProjectSnapshot } from "../app-types";
import { clearAppLogs, getAppLogEntries } from "../telemetry/app-log-store";
import { useBuildPipeline } from "./use-build-pipeline";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("../project/first-pages", () => ({ scheduleFirstPage: vi.fn() }));
afterEach(() => {
  cleanup();
  clearAppLogs();
  vi.mocked(invoke).mockReset();
});

const PROJECT = {
  root: "/project",
  manifest: { rootDocuments: [{ path: "main.tex", name: "main", isDefault: true }] },
  files: [{ name: "main.tex", path: "main.tex", kind: "tex", children: [] }],
} as unknown as ProjectSnapshot;

const BUILT = {
  success: true, hasPdf: true, log: "", durationMs: 1, diagnostics: [], rootDocument: "main.tex",
  steps: [], pages: null, synctex: null,
};

describe("an engine chosen between a build ending and its PDF being read", () => {
  it("reports no error, and the queued rebuild shows its own PDF", async () => {
    vi.spyOn(URL, "createObjectURL").mockReturnValue("blob:pdf");
    let refuse = () => {};
    let reads = 0;
    vi.mocked(invoke).mockImplementation(async (command) => {
      if (command === "build_project") return BUILT;
      if (command === "document_engine_change_holds") return true;
      if (command === "read_project_file") return "";
      if (command !== "read_compiled_pdf") throw new Error(`unexpected ${command}`);
      if (reads++) return new TextEncoder().encode("%PDF-1.5 rebuilt").buffer;
      return new Promise((_, reject) => { refuse = () => reject(new Error("This document's engine changed since its PDF was made.")); });
    });
    const ref = <T,>(current: T) => ({ current });
    const view = renderHook(() => useBuildPipeline({
      project: PROJECT, projectRef: ref(PROJECT), setProject: vi.fn(), projectGenerationRef: ref(1),
      activeFileRef: ref("main.tex"), sourceRef: ref(""), savedSourceRef: ref(""),
      agent: { takePendingCompiles: () => [], reportCompiles: vi.fn() },
      openDiagnosticRef: ref(async () => {}), onMissingTex: vi.fn(), autoBuildModeRef: ref("automatic" as const),
    }));
    await act(async () => { void view.result.current.runBuild(false, { requested: true }); });
    await vi.waitFor(() => expect(reads).toBe(1));
    // What choosing an engine in the menu asks for while the pipeline is busy.
    await act(async () => {
      void view.result.current.runBuild(false, { requested: true, document: { projectRoot: PROJECT.root, path: "main.tex", change: 1 } });
    });
    await act(async () => refuse());
    await vi.waitFor(() => expect(view.result.current.building).toBe(false));
    expect(reads).toBe(2);
    expect(view.result.current.pdfUrl).toBe("blob:pdf");
    expect(getAppLogEntries().filter((entry) => entry.level === "error")).toEqual([]);
  });
});
