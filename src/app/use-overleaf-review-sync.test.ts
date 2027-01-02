import { act, cleanup, renderHook, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import * as appUtils from "../app-utils";
import { reviewMode } from "../history/review-mode-store";
import * as reviewModeExtension from "../history/review-mode-extension";
import type { AcceptExpectation } from "./use-document-store";
import { useOverleafWorkspace, type OverleafWorkspaceDeps } from "./use-overleaf-workspace";
import { remoteFixture } from "./use-overleaf-workspace.test-helpers";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn(async () => () => undefined) }));
afterEach(() => {
  cleanup();
  vi.mocked(invoke).mockReset();
  localStorage.clear();
});
describe("Overleaf Review sync promotion and holds", () => {
  it("pauses live realtime before promoting and full-rejoins afterwards", async () => {
    const order: string[] = [];
    const joinCalls: unknown[] = [];
    let leaveFinished = false;
    let leaveFinishedAtPromote = false;
    let finishLeave: (() => void) | null = null;
    const currentDisk = "old caption\nlocal edit";
    let syncTrackChanges = false;
    const chooseSpy = vi.spyOn(appUtils, "chooseAction").mockResolvedValue("confirm");
    const baseInvoke = async (command: string, args?: unknown) => {
      order.push(command);
      if (command === "overleaf_link") {
        return {
          projectId: "ol-paper",
          projectName: "Paper",
          host: "https://www.overleaf.com",
          paused: false,
          syncVia: "rest",
          permission: "readAndWrite",
          syncTrackChanges,
          autoMoveAgentEdits: false,
          trackChangesCapability: "supported",
          trackChangesCheckedAt: new Date().toISOString(),
        };
      }
      if (command === "overleaf_status") {
        return { connected: true, expired: false, host: "https://www.overleaf.com" };
      }
      if (command === "overleaf_probe") {
        return { versionKnown: true, changed: false, localChanged: false, remoteVersion: 1 };
      }
      if (command === "overleaf_probe_track_changes") return "supported";
      if (command === "review_mode_load") {
        return { startedAt: "t1", bases: { "section.tex": "old caption" }, excluded: [] };
      }
      if (command === "review_mode_save_base" || command === "review_mode_stop") return null;
      if (command === "read_project_file") return currentDisk;
      if (command === "overleaf_rt_connect") {
        return {
          publicId: "me",
          docs: [{ id: "section", path: "section.tex" }],
          entities: [],
          permission: "readAndWrite",
          trackChanges: false,
          userId: "me",
        };
      }
      if (command === "overleaf_rt_join_doc") {
        joinCalls.push(args);
        return { text: currentDisk, version: 4, comments: [], changes: [], caughtUp: [], resumed: false };
      }
      if (command === "overleaf_rt_leave_doc") {
        await new Promise<void>((resolve) => { finishLeave = resolve; });
        leaveFinished = true;
        return null;
      }
      if (command === "overleaf_promote_hunks") {
        leaveFinishedAtPromote = leaveFinished;
        return {
          kind: "promoted",
          sentCount: 1,
          revertedPlainCount: 0,
          acceptedIndices: [0],
          updatedLocalText: null,
          acceptedBaseReplacements: [],
        };
      }
      if (command === "overleaf_set_sync_track_changes") {
        syncTrackChanges = Boolean((args as { enabled?: boolean } | undefined)?.enabled);
        return null;
      }
      return [];
    };
    const { deps } = remoteFixture();
    deps.sourceRef.current = deps.savedSourceRef.current = currentDisk;
    const project = {
      root: "/project",
      files: [],
      manifest: { schemaVersion: 1, projectId: "paper", name: "Paper", rootDocuments: [], primaryBibliography: "references.bib", trusted: false },
    };
    const fullDeps: OverleafWorkspaceDeps = {
      ...deps,
      project,
      activeFile: "section.tex",
      source: currentDisk,
      accept: vi.fn((path: string, content: string, expect: "clean" | AcceptExpectation) => {
        if (expect === "clean") {
          deps.savedSourceRef.current = deps.sourceRef.current = content;
          return true;
        }
        return deps.accept(path, content, expect);
      }),
      activePaper: null,
      activeAsset: null,
      editorPosition: null,
      editorPositionRef: { current: null },
      build: null,
      saveGeneration: 0,
      savedPathsRef: { current: new Set() },
      wholeFileEditingPaths: [],
      wholeFileDraftPaths: [],
      save: vi.fn(async () => true),
      compile: vi.fn(async () => {}),
      loadFile: vi.fn(async () => true),
      refreshProject: vi.fn(async () => project),
      openProjectFile: vi.fn(),
      overleafSyncingRef: { current: false },
      overleafSyncSettledRef: { current: null },
      resolveOverleafSyncRef: { current: null },
      openOverleafSettingsRef: { current: vi.fn() },
    };
    try {
      vi.mocked(invoke).mockImplementation(baseInvoke as typeof invoke);
      await reviewMode.load("/project");
      localStorage.setItem("lattice.overleaf.sync-mode.v1", "live");
      const view = renderHook(() => useOverleafWorkspace(fullDeps));
      await waitFor(() => expect(view.result.current.overleafRealtime.liveFile).toBe(true));
      order.length = 0;
      joinCalls.length = 0;
      let togglePromise!: Promise<void>;
      await act(async () => {
        togglePromise = view.result.current.toggleOverleafTrackChanges(true);
        await new Promise((resolve) => setTimeout(resolve, 0));
      });
      expect(finishLeave).not.toBeNull();
      expect(order.indexOf("overleaf_promote_hunks")).toBe(-1);
      await act(async () => {
        finishLeave?.();
        await togglePromise;
      });
      expect(leaveFinishedAtPromote).toBe(true);
      await waitFor(() => expect(joinCalls.length).toBeGreaterThan(0));
      expect((joinCalls[0] as { fromVersion?: unknown })?.fromVersion).toBeNull();
    } finally {
      chooseSpy.mockRestore();
      await reviewMode.stop();
    }
  });


  it("keeps held Agent edits blocked after local Accept and releases them on Reject back to baseline", async () => {
    let disk = "base text";
    const baseInvoke = async (command: string, args?: unknown) => {
      if (command === "overleaf_link") {
        return {
          projectId: "ol-paper",
          projectName: "Paper",
          host: "https://www.overleaf.com",
          paused: false,
          syncVia: "rest",
          permission: "readAndWrite",
          syncTrackChanges: true,
          autoMoveAgentEdits: false,
          trackChangesCapability: "supported",
          trackChangesCheckedAt: new Date().toISOString(),
        };
      }
      if (command === "overleaf_status") {
        return { connected: true, expired: false, host: "https://www.overleaf.com" };
      }
      if (command === "overleaf_probe") {
        return { versionKnown: true, changed: false, localChanged: false, remoteVersion: 1 };
      }
      if (command === "overleaf_probe_track_changes") return "supported";
      if (command === "review_mode_load") {
        return { startedAt: "t1", bases: { "section.tex": "base text" }, excluded: [] };
      }
      if (command === "review_mode_save_base" || command === "review_mode_stop") return null;
      if (command === "read_project_file") return disk;
      if (command === "overleaf_rt_connect") {
        return {
          publicId: "me",
          docs: [{ id: "section", path: "section.tex" }],
          entities: [],
          permission: "readAndWrite",
          trackChanges: false,
          userId: "me",
        };
      }
      if (command === "overleaf_rt_join_doc") {
        return { text: "base text", version: 4, comments: [], changes: [], caughtUp: [], resumed: false };
      }
      if (command === "overleaf_rt_leave_doc") return null;
      void args;
      return [];
    };
    const { deps } = remoteFixture();
    deps.sourceRef.current = deps.savedSourceRef.current = disk;
    const project = {
      root: "/project",
      files: [],
      manifest: { schemaVersion: 1, projectId: "paper", name: "Paper", rootDocuments: [], primaryBibliography: "references.bib", trusted: false },
    };
    const baseDeps: OverleafWorkspaceDeps = {
      ...deps,
      project,
      activeFile: "section.tex",
      source: disk,
      accept: vi.fn(() => true),
      activePaper: null,
      activeAsset: null,
      editorPosition: null,
      editorPositionRef: { current: null },
      build: null,
      saveGeneration: 0,
      savedPathsRef: { current: new Set() },
      wholeFileEditingPaths: [],
      wholeFileDraftPaths: [],
      save: vi.fn(async () => true),
      compile: vi.fn(async () => {}),
      loadFile: vi.fn(async () => true),
      refreshProject: vi.fn(async () => project),
      openProjectFile: vi.fn(),
      overleafSyncingRef: { current: false },
      overleafSyncSettledRef: { current: null },
      resolveOverleafSyncRef: { current: null },
      openOverleafSettingsRef: { current: vi.fn() },
    };
    let view: ReturnType<typeof renderHook<ReturnType<typeof useOverleafWorkspace>, { source: string }>> | undefined;
    let view2: ReturnType<typeof renderHook<ReturnType<typeof useOverleafWorkspace>, { source: string }>> | undefined;
    try {
      vi.mocked(invoke).mockImplementation(baseInvoke as typeof invoke);
      await reviewMode.load("/project");
      localStorage.setItem("lattice.overleaf.sync-mode.v1", "live");
      view = renderHook(({ source }) => useOverleafWorkspace({ ...baseDeps, source }), {
        initialProps: { source: disk },
      });
      await waitFor(() => expect(view!.result.current.overleafRealtime.liveFile).toBe(true));

      // Case 1: Agent edits file -> held -> user clicks local Accept (base advances).
      disk = "agent text";
      deps.sourceRef.current = deps.savedSourceRef.current = disk;
      act(() => {
        view!.result.current.noteExternalEdits(["section.tex"]);
        reviewMode.pushBase("section.tex", "agent text");
      });
      view.rerender({ source: disk });
      await act(async () => { await new Promise((resolve) => setTimeout(resolve, 0)); });
      expect(JSON.parse(localStorage.getItem("lattice.overleaf.held-agent-paths.v1:/project") ?? "[]"))
        .toEqual(["section.tex"]);
      expect(Object.keys(JSON.parse(localStorage.getItem("lattice.overleaf.hold-base-fingerprints.v1:/project") ?? "{}")))
        .toEqual(["section.tex"]);
      view.unmount();
      view = undefined;

      // Case 2: Reset hold against "base text", Agent edits to "agent text", then local Reject reverts to "base text".
      disk = "base text";
      deps.sourceRef.current = deps.savedSourceRef.current = disk;
      localStorage.clear();
      localStorage.setItem("lattice.overleaf.sync-mode.v1", "live");
      await reviewMode.load("/project");
      view2 = renderHook(({ source }) => useOverleafWorkspace({ ...baseDeps, source }), {
        initialProps: { source: "base text" },
      });
      await waitFor(() => expect(view2!.result.current.overleafRealtime.liveFile).toBe(true));
      disk = "agent text";
      deps.sourceRef.current = deps.savedSourceRef.current = disk;
      act(() => {
        view2!.result.current.noteExternalEdits(["section.tex"]);
      });
      view2.rerender({ source: disk });
      expect(JSON.parse(localStorage.getItem("lattice.overleaf.held-agent-paths.v1:/project") ?? "[]"))
        .toEqual(["section.tex"]);
      expect(Object.keys(JSON.parse(localStorage.getItem("lattice.overleaf.hold-base-fingerprints.v1:/project") ?? "{}")))
        .toEqual(["section.tex"]);
      disk = "base text";
      deps.sourceRef.current = deps.savedSourceRef.current = disk;
      view2.rerender({ source: disk });
      await waitFor(() => {
        expect(localStorage.getItem("lattice.overleaf.held-agent-paths.v1:/project")).toBeNull();
        expect(localStorage.getItem("lattice.overleaf.hold-base-fingerprints.v1:/project")).toBeNull();
      });
    } finally {
      view?.unmount();
      view2?.unmount();
      await reviewMode.stop();
    }
  });


  it("ignores deleted tracked files when enabling Overleaf Review sync", async () => {
    let syncTrackChanges = false;
    const baseInvoke = async (command: string, args?: unknown) => {
      if (command === "overleaf_link") {
        return {
          projectId: "ol-paper",
          projectName: "Paper",
          host: "https://www.overleaf.com",
          paused: false,
          syncVia: "rest",
          permission: "readAndWrite",
          syncTrackChanges,
          autoMoveAgentEdits: false,
          trackChangesCapability: "supported",
          trackChangesCheckedAt: new Date().toISOString(),
        };
      }
      if (command === "overleaf_status") {
        return { connected: true, expired: false, host: "https://www.overleaf.com" };
      }
      if (command === "overleaf_probe") {
        return { versionKnown: true, changed: false, localChanged: false, remoteVersion: 1 };
      }
      if (command === "overleaf_probe_track_changes") return "supported";
      if (command === "review_mode_load") {
        return { startedAt: "t1", bases: { "section.tex": "clean", "deleted.tex": "gone" }, excluded: [] };
      }
      if (command === "read_project_file") {
        const path = (args as { path?: string } | undefined)?.path;
        if (path === "deleted.tex") throw new Error("No such file");
        return "clean";
      }
      if (command === "stat_project_file") {
        const path = (args as { path?: string } | undefined)?.path;
        return { exists: path !== "deleted.tex" };
      }
      if (command === "overleaf_set_sync_track_changes") {
        syncTrackChanges = Boolean((args as { enabled?: boolean } | undefined)?.enabled);
        return null;
      }
      if (command === "overleaf_rt_connect") {
        return {
          publicId: "me",
          docs: [{ id: "section", path: "section.tex" }],
          entities: [],
          permission: "readAndWrite",
          trackChanges: false,
          userId: "me",
        };
      }
      if (command === "overleaf_rt_join_doc") {
        return { text: "clean", version: 4, comments: [], changes: [], caughtUp: [], resumed: false };
      }
      return [];
    };
    const { deps } = remoteFixture();
    deps.sourceRef.current = deps.savedSourceRef.current = "clean";
    const project = {
      root: "/project",
      files: [],
      manifest: { schemaVersion: 1, projectId: "paper", name: "Paper", rootDocuments: [], primaryBibliography: "references.bib", trusted: false },
    };
    const fullDeps: OverleafWorkspaceDeps = {
      ...deps,
      project,
      activeFile: "section.tex",
      source: "clean",
      accept: vi.fn(() => true),
      activePaper: null,
      activeAsset: null,
      editorPosition: null,
      editorPositionRef: { current: null },
      build: null,
      saveGeneration: 0,
      savedPathsRef: { current: new Set() },
      wholeFileEditingPaths: [],
      wholeFileDraftPaths: [],
      save: vi.fn(async () => true),
      compile: vi.fn(async () => {}),
      loadFile: vi.fn(async () => true),
      refreshProject: vi.fn(async () => project),
      openProjectFile: vi.fn(),
      overleafSyncingRef: { current: false },
      overleafSyncSettledRef: { current: null },
      resolveOverleafSyncRef: { current: null },
      openOverleafSettingsRef: { current: vi.fn() },
    };
    try {
      vi.mocked(invoke).mockImplementation(baseInvoke as typeof invoke);
      await reviewMode.load("/project");
      localStorage.setItem("lattice.overleaf.sync-mode.v1", "live");
      const view = renderHook(() => useOverleafWorkspace(fullDeps));
      await waitFor(() => expect(view.result.current.overleafRealtime.liveFile).toBe(true));
      await act(async () => {
        await view.result.current.toggleOverleafTrackChanges(true);
      });
      expect(invoke).toHaveBeenCalledWith("stat_project_file", { path: "deleted.tex" });
      expect(invoke).toHaveBeenCalledWith("overleaf_set_sync_track_changes", {
        projectRoot: "/project",
        enabled: true,
      });

      // Negative check: unreadable existing file (stat.exists === true) must fail closed.
      vi.mocked(invoke).mockClear();
      syncTrackChanges = false;
      vi.mocked(invoke).mockImplementation(async (command: string, args?: unknown) => {
        if (command === "stat_project_file") return { exists: true };
        return baseInvoke(command, args);
      });
      await act(async () => {
        await view.result.current.toggleOverleafTrackChanges(true);
      });
      expect(invoke).toHaveBeenCalledWith("stat_project_file", { path: "deleted.tex" });
      expect(invoke).not.toHaveBeenCalledWith("overleaf_set_sync_track_changes", expect.anything());
    } finally {
      await reviewMode.stop();
    }
  });


  it("blocks overleaf_sync while toggleOverleafTrackChanges is promoting so it is never uploaded plain", async () => {
    let releasePromote: (() => void) | null = null;
    let syncCalled = false;
    const currentDisk = "old caption\nlocal edit";
    let syncTrackChanges = false;
    const chooseSpy = vi.spyOn(appUtils, "chooseAction").mockResolvedValue("confirm");
    const baseInvoke = async (command: string, args?: unknown) => {
      if (command === "overleaf_link") {
        return {
          projectId: "ol-paper",
          projectName: "Paper",
          host: "https://www.overleaf.com",
          paused: false,
          syncVia: "rest",
          permission: "readAndWrite",
          syncTrackChanges,
          autoMoveAgentEdits: false,
          trackChangesCapability: "supported",
          trackChangesCheckedAt: new Date().toISOString(),
        };
      }
      if (command === "overleaf_status") {
        return { connected: true, expired: false, host: "https://www.overleaf.com" };
      }
      if (command === "overleaf_probe") {
        return { versionKnown: true, changed: false, localChanged: false, remoteVersion: 1 };
      }
      if (command === "overleaf_probe_track_changes") return "supported";
      if (command === "review_mode_load") {
        return { startedAt: "t1", bases: { "section.tex": "old caption" }, excluded: [] };
      }
      if (command === "read_project_file") return currentDisk;
      if (command === "overleaf_rt_connect") {
        return {
          publicId: "me",
          docs: [{ id: "section", path: "section.tex" }],
          entities: [],
          permission: "readAndWrite",
          trackChanges: false,
          userId: "me",
        };
      }
      if (command === "overleaf_rt_join_doc") {
        return { text: currentDisk, version: 4, comments: [], changes: [], caughtUp: [], resumed: false };
      }
      if (command === "overleaf_rt_leave_doc") return null;
      if (command === "overleaf_promote_hunks") {
        await new Promise<void>((resolve) => { releasePromote = resolve; });
        return {
          kind: "promoted",
          sentCount: 1,
          revertedPlainCount: 0,
          acceptedIndices: [0],
          updatedLocalText: null,
          acceptedBaseReplacements: [],
        };
      }
      if (command === "overleaf_sync") {
        syncCalled = true;
        return {
          pushed: [], pulled: [], merged: [], conflicts: [], deletedLocal: [],
          skippedRemoteDeletes: [], readOnly: false, editedDuringSync: [],
        };
      }
      if (command === "overleaf_set_sync_track_changes") {
        syncTrackChanges = Boolean((args as { enabled?: boolean } | undefined)?.enabled);
        return null;
      }
      return [];
    };
    const { deps } = remoteFixture();
    deps.sourceRef.current = deps.savedSourceRef.current = currentDisk;
    const project = {
      root: "/project",
      files: [],
      manifest: { schemaVersion: 1, projectId: "paper", name: "Paper", rootDocuments: [], primaryBibliography: "references.bib", trusted: false },
    };
    const fullDeps: OverleafWorkspaceDeps = {
      ...deps,
      project,
      activeFile: "section.tex",
      source: currentDisk,
      accept: vi.fn(() => true),
      activePaper: null,
      activeAsset: null,
      editorPosition: null,
      editorPositionRef: { current: null },
      build: null,
      saveGeneration: 0,
      savedPathsRef: { current: new Set() },
      wholeFileEditingPaths: [],
      wholeFileDraftPaths: [],
      save: vi.fn(async () => true),
      compile: vi.fn(async () => {}),
      loadFile: vi.fn(async () => true),
      refreshProject: vi.fn(async () => project),
      openProjectFile: vi.fn(),
      overleafSyncingRef: { current: false },
      overleafSyncSettledRef: { current: null },
      resolveOverleafSyncRef: { current: null },
      openOverleafSettingsRef: { current: vi.fn() },
    };
    let view: ReturnType<typeof renderHook<ReturnType<typeof useOverleafWorkspace>, void>> | undefined;
    try {
      vi.mocked(invoke).mockImplementation(baseInvoke as typeof invoke);
      await reviewMode.load("/project");
      localStorage.setItem("lattice.overleaf.sync-mode.v1", "live");
      view = renderHook(() => useOverleafWorkspace(fullDeps));
      await waitFor(() => expect(view!.result.current.overleafRealtime.liveFile).toBe(true));
      let togglePromise!: Promise<void>;
      await act(async () => {
        togglePromise = view!.result.current.toggleOverleafTrackChanges(true);
      });
      await waitFor(() => expect(releasePromote).not.toBeNull());
      await act(async () => {
        await view!.result.current.runOverleafSync();
      });
      expect(syncCalled).toBe(false);
      await act(async () => {
        releasePromote?.();
        await togglePromise;
      });
      expect(invoke).toHaveBeenCalledWith("overleaf_set_sync_track_changes", {
        projectRoot: "/project",
        enabled: true,
      });
    } finally {
      view?.unmount();
      chooseSpy.mockRestore();
      await reviewMode.stop();
    }
  });


  it("serializes overleaf_sync beforeSync with promoteLocalHunksToOverleaf", async () => {
    let releaseBeforeSync: (() => void) | null = null;
    let releaseSync: (() => void) | null = null;
    let syncLiveArg: string[] | null = null;
    let promoteCalled = false;
    const currentDisk = "old caption\nlocal edit";
    const hookRef: { current: reviewModeExtension.LocalMoveToOverleafHook | null } = { current: null };
    const hookSpy = vi.spyOn(reviewModeExtension, "setLocalMoveToOverleafHook").mockImplementation((hook) => {
      if (hook) hookRef.current = hook;
    });
    const beforeSyncSpy = vi.spyOn(reviewMode, "beforeSync").mockImplementation(async () => {
      await new Promise<void>((resolve) => { releaseBeforeSync = resolve; });
      return null;
    });
    const baseInvoke = async (command: string, args?: unknown) => {
      if (command === "overleaf_link") {
        return {
          projectId: "ol-paper",
          projectName: "Paper",
          host: "https://www.overleaf.com",
          paused: false,
          syncVia: "rest",
          permission: "readAndWrite",
          syncTrackChanges: true,
          autoMoveAgentEdits: false,
          trackChangesCapability: "supported",
          trackChangesCheckedAt: new Date().toISOString(),
        };
      }
      if (command === "overleaf_status") {
        return { connected: true, expired: false, host: "https://www.overleaf.com" };
      }
      if (command === "overleaf_probe") {
        return { versionKnown: true, changed: false, localChanged: false, remoteVersion: 1 };
      }
      if (command === "overleaf_probe_track_changes") return "supported";
      if (command === "review_mode_load") {
        return { startedAt: "t1", bases: { "section.tex": "old caption" }, excluded: [] };
      }
      if (command === "read_project_file") return currentDisk;
      if (command === "overleaf_rt_connect") {
        return {
          publicId: "me",
          docs: [{ id: "section", path: "section.tex" }],
          entities: [],
          permission: "readAndWrite",
          trackChanges: false,
          userId: "me",
        };
      }
      if (command === "overleaf_rt_join_doc") {
        return { text: currentDisk, version: 4, comments: [], changes: [], caughtUp: [], resumed: false };
      }
      if (command === "overleaf_rt_leave_doc") return null;
      if (command === "overleaf_sync") {
        syncLiveArg = ((args as { live?: string[] } | undefined)?.live ?? []).slice();
        await new Promise<void>((resolve) => { releaseSync = resolve; });
        return {
          pushed: [], pulled: [], merged: [], conflicts: [], deletedLocal: [],
          skippedRemoteDeletes: [], readOnly: false, editedDuringSync: [],
        };
      }
      if (command === "overleaf_promote_hunks") {
        promoteCalled = true;
        return {
          kind: "promoted",
          sentCount: 1,
          revertedPlainCount: 0,
          acceptedIndices: [0],
          updatedLocalText: null,
          acceptedBaseReplacements: [],
        };
      }
      return [];
    };
    const { deps } = remoteFixture();
    deps.sourceRef.current = deps.savedSourceRef.current = currentDisk;
    const project = {
      root: "/project",
      files: [],
      manifest: { schemaVersion: 1, projectId: "paper", name: "Paper", rootDocuments: [], primaryBibliography: "references.bib", trusted: false },
    };
    const fullDeps: OverleafWorkspaceDeps = {
      ...deps,
      project,
      activeFile: "section.tex",
      source: currentDisk,
      accept: vi.fn(() => true),
      activePaper: null,
      activeAsset: null,
      editorPosition: null,
      editorPositionRef: { current: null },
      build: null,
      saveGeneration: 0,
      savedPathsRef: { current: new Set() },
      wholeFileEditingPaths: [],
      wholeFileDraftPaths: [],
      save: vi.fn(async () => true),
      compile: vi.fn(async () => {}),
      loadFile: vi.fn(async () => true),
      refreshProject: vi.fn(async () => project),
      openProjectFile: vi.fn(),
      overleafSyncingRef: { current: false },
      overleafSyncSettledRef: { current: null },
      resolveOverleafSyncRef: { current: null },
      openOverleafSettingsRef: { current: vi.fn() },
    };
    let view: ReturnType<typeof renderHook<ReturnType<typeof useOverleafWorkspace>, void>> | undefined;
    try {
      vi.mocked(invoke).mockImplementation(baseInvoke as typeof invoke);
      await reviewMode.load("/project");
      localStorage.setItem("lattice.overleaf.sync-mode.v1", "live");
      view = renderHook(() => useOverleafWorkspace(fullDeps));
      await waitFor(() => expect(view!.result.current.overleafRealtime.liveFile).toBe(true));
      await waitFor(() => expect(hookRef.current?.enabled && hookRef.current?.available).toBe(true));
      let syncPromise!: Promise<void>;
      await act(async () => {
        syncPromise = view!.result.current.runOverleafSync();
      });
      await waitFor(() => expect(releaseBeforeSync).not.toBeNull());
      await act(async () => {
        hookRef.current!.onMoveHunk(
          "section.tex",
          { from: 11, to: currentDisk.length, baseFrom: 11, baseTo: 11 },
          "old caption",
          currentDisk,
        );
      });
      // Promote must wait until overleaf_sync settles, and overleaf_sync must see section.tex in live.
      expect(promoteCalled).toBe(false);
      await act(async () => { releaseBeforeSync?.(); });
      await waitFor(() => expect(releaseSync).not.toBeNull());
      expect(syncLiveArg).toContain("section.tex");
      expect(promoteCalled).toBe(false);
      await act(async () => {
        releaseSync?.();
        await syncPromise;
      });
      await waitFor(() => expect(promoteCalled).toBe(true));
    } finally {
      view?.unmount();
      hookSpy.mockRestore();
      beforeSyncSpy.mockRestore();
      await reviewMode.stop();
    }
  });

});
