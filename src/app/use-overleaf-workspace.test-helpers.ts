/* eslint-disable lingui/no-unlocalized-strings -- test fixture */
import { act, renderHook } from "@testing-library/react";
import { vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import type { ProjectSnapshot } from "../app-types";
import { diffToOps } from "../overleaf/ot";
import { applyOverleafRemoteText } from "./overleaf-remote-text";
import type { AcceptExpectation } from "./use-document-store";
import { useOverleafWorkspace, type OverleafWorkspaceDeps } from "./use-overleaf-workspace";

export function realtimeReply(command: string, serverText: string) {
  if (command === "overleaf_rt_connect") return {
    publicId: "me", docs: [{ id: "section", path: "section.tex" }], entities: [],
    permission: "readAndWrite", trackChanges: false, userId: "me",
  };
  if (command === "overleaf_rt_join_doc") return {
    text: serverText, version: 4, comments: [], changes: [], caughtUp: [], resumed: false,
  };
}

export function remoteFixture() {
  const deps: Parameters<typeof applyOverleafRemoteText>[0] = {
    projectRef: { current: { root: "/project" } as ProjectSnapshot },
    projectOperationGenerationRef: { current: 1 },
    activeFileRef: { current: "section.tex" },
    sourceRef: { current: "old caption" },
    savedSourceRef: { current: "old caption" },
    // The open documents' compare-and-swap: only a buffer still holding `expect` takes the text.
    accept: vi.fn((path: string, content: string, expect: AcceptExpectation) => {
      if (deps.activeFileRef.current !== path || (expect.text !== undefined && deps.sourceRef.current !== expect.text)
        || (expect.saved !== undefined && deps.savedSourceRef.current !== expect.saved)) return false;
      const shown = expect.show ? expect.show(deps.sourceRef.current) : content;
      if (shown === null) return false;
      deps.savedSourceRef.current = content;
      deps.sourceRef.current = shown;
      return true;
    }),
  };
  // A co-author's operation, which turns the caption into "remote caption".
  const context = {
    projectRoot: "/project", path: "section.tex", baseContent: "old caption",
    ops: diffToOps("old caption", "remote caption"), carryTyping: true, isCurrent: () => true,
  };
  return { deps, context };
}

export function syncFixture() {
  const { deps: remote } = remoteFixture();
  let disk = "old caption";
  let server = disk;
  let finishSync: (() => void) | undefined;
  let holdSync = false;
  let conflict = false;
  let failSync = false;
  let deleted = false;
  const editedDuringSync: string[] = [];
  const project = {
    root: "/project", files: [],
    manifest: { schemaVersion: 1, projectId: "paper", name: "Paper", rootDocuments: [], primaryBibliography: "references.bib", trusted: false },
  };
  const deps: OverleafWorkspaceDeps = {
    ...remote, project, activeFile: "section.tex", source: "old caption",
    accept: vi.fn((path: string, content: string, expect: "clean" | AcceptExpectation) => {
      if (expect === "clean") {
        if (remote.activeFileRef.current !== path || remote.sourceRef.current !== remote.savedSourceRef.current) return false;
        remote.savedSourceRef.current = remote.sourceRef.current = content;
        return true;
      }
      return remote.accept(path, content, expect);
    }),
    activePaper: null, activeAsset: null,
    editorPosition: null, editorPositionRef: { current: null }, build: null,
    saveGeneration: 0, savedPathsRef: { current: new Set() },
    wholeFileEditingPaths: [], wholeFileDraftPaths: [], save: vi.fn(async () => true), compile: vi.fn(async () => {}),
    loadFile: vi.fn(async (_path, options) => {
      if (options?.canCommit?.() === false) return false;
      remote.sourceRef.current = remote.savedSourceRef.current = deps.source = disk;
      return true;
    }),
    refreshProject: vi.fn(async () => project), openProjectFile: vi.fn(),
    overleafSyncingRef: { current: false }, overleafSyncSettledRef: { current: null },
    resolveOverleafSyncRef: { current: null }, openOverleafSettingsRef: { current: vi.fn() },
  };
  vi.mocked(invoke).mockImplementation(async (command) => {
    if (command === "overleaf_link") return { projectId: "ol-paper", projectName: "Paper", host: "https://www.overleaf.com", paused: false };
    if (command === "overleaf_status") return { connected: true, host: "https://www.overleaf.com" };
    if (command === "overleaf_probe") return { versionKnown: true, changed: false, localChanged: false, remoteVersion: 1 };
    if (command === "read_project_file") return disk;
    if (command.startsWith("overleaf_rt_")) return realtimeReply(command, server) ?? [];
    if (command === "overleaf_sync") {
      if (failSync) {
        failSync = false;
        throw new Error("error decoding response body");
      }
      const uploaded = disk;
      if (holdSync) await new Promise<void>((resolve) => { finishSync = resolve; });
      server = uploaded;
      return {
        pushed: conflict || deleted ? [] : ["section.tex"], pulled: [], merged: [],
        conflicts: conflict ? [{ path: "section.tex", setAside: ".research/overleaf-conflicts/20261108-0217/section.tex", markers: true }] : [],
        deletedLocal: [], skippedRemoteDeletes: deleted ? ["section.tex"] : [], readOnly: false,
        editedDuringSync: editedDuringSync.splice(0),
      };
    }
    return [];
  });
  return {
    deps,
    edit: (text: string) => { disk = text; },
    hold: () => { holdSync = true; },
    conflict: (alreadyResolved = false) => {
      conflict = true;
      if (!alreadyResolved) disk = "<<<<<<< ours\nlocal\n=======\nremote\n>>>>>>> theirs\n";
    },
    failOnce: () => { failSync = true; },
    deleteFile: () => { deleted = true; },
    /** The next sync reports `path` changed on disk while it ran. */
    editDuringSync: (path: string) => { editedDuringSync.push(path); },
    finish: () => { holdSync = false; finishSync?.(); },
    server: () => server,
  };
}

/** Mount the workspace over `syncFixture` in `mode`, on fake timers the tests advance. */
export function mountWorkspace(mode: "live" | "manual", prepare?: (fixture: ReturnType<typeof syncFixture>) => void) {
  vi.useFakeTimers({ shouldAdvanceTime: true });
  localStorage.setItem("lattice.overleaf.sync-mode.v1", mode);
  const fixture = syncFixture();
  prepare?.(fixture);
  const view = renderHook(() => useOverleafWorkspace(fixture.deps));
  const realtime = () => view.result.current.overleafRealtime;
  const advance = (ms: number) => act(async () => { await vi.advanceTimersByTimeAsync(ms); });
  const suspend = () => act(() => realtime().suspendPaths(["section.tex"]));
  const synced = () => vi.mocked(invoke).mock.calls.some(([command]) => command === "overleaf_sync");
  return { fixture, view, realtime, advance, suspend, synced };
}
