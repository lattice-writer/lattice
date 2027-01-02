import { act, cleanup, renderHook, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { createOverleafConnectionStore } from "../overleaf/overleaf-connection-store";
import { useOverleafRealtime } from "../overleaf/use-overleaf-realtime";
import * as appUtils from "../app-utils";
import { reviewMode } from "../history/review-mode-store";
import * as reviewModeExtension from "../history/review-mode-extension";
import { useOverleafWorkspace, type OverleafWorkspaceDeps } from "./use-overleaf-workspace";
import { remoteFixture } from "./use-overleaf-workspace.test-helpers";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn(async () => () => undefined) }));
afterEach(() => {
  cleanup();
  vi.mocked(invoke).mockReset();
  localStorage.clear();
});
describe("Overleaf Review toggle and lifecycle guards", () => {
  it("preserves forceFullJoin for a non-active doc resumed while leaving", async () => {
    const joinCalls: { docId: string; fromVersion: number | null }[] = [];
    let releaseLeaveB: (() => void) | null = null;
    vi.mocked(invoke).mockImplementation(async (command: string, args?: unknown) => {
      if (command === "overleaf_rt_connect") {
        return {
          publicId: "me",
          docs: [{ id: "doc-a", path: "a.tex" }, { id: "doc-b", path: "b.tex" }],
          entities: [],
          permission: "readAndWrite",
          trackChanges: false,
          userId: "me",
        };
      }
      if (command === "overleaf_rt_join_doc") {
        const { docId, fromVersion } = args as { docId: string; fromVersion: number | null };
        joinCalls.push({ docId, fromVersion });
        return {
          text: docId === "doc-b" ? "hello" : "alpha",
          version: 4,
          comments: [],
          changes: [],
          caughtUp: [],
          resumed: false,
        };
      }
      if (command === "overleaf_rt_leave_doc") {
        const { docId } = args as { docId: string };
        if (docId === "doc-b") {
          await new Promise<void>((resolve) => { releaseLeaveB = resolve; });
        }
        return null;
      }
      return [];
    });
    const store = createOverleafConnectionStore();
    const onNotice = vi.fn();
    const onRemoteText = vi.fn(async () => true);
    const view = renderHook(
      ({ activeFile }) => useOverleafRealtime({
        store,
        enabled: true,
        documents: true,
        projectRoot: "/project",
        activeFile,
        onNotice,
        onRemoteText,
      }),
      { initialProps: { activeFile: "b.tex" } },
    );
    try {
      await waitFor(() => expect(view.result.current.liveFile).toBe(true));
      // Switch to a.tex so b.tex starts draining its leave IPC.
      view.rerender({ activeFile: "a.tex" });
      await waitFor(() => expect(releaseLeaveB).not.toBeNull());
      // Pause and resume b.tex with forceFullJoin while b.tex is NOT active.
      act(() => {
        void view.result.current.pausePaths(["b.tex"]);
        view.result.current.resumePaths(["b.tex"], { forceFullJoin: true });
      });
      await act(async () => {
        releaseLeaveB?.();
        await new Promise((resolve) => setTimeout(resolve, 0));
      });
      joinCalls.length = 0;
      // Reopening b.tex must send a full join (fromVersion: null), not a parked stale version.
      view.rerender({ activeFile: "b.tex" });
      await waitFor(() => expect(joinCalls.some((c) => c.docId === "doc-b")).toBe(true));
      expect(joinCalls.find((c) => c.docId === "doc-b")?.fromVersion).toBeNull();
    } finally {
      view.unmount();
    }
  });


  it("keeps forceFullJoin when reload is cancelled during pendingLeave", async () => {
    const joinCalls: { docId: string; fromVersion: number | null }[] = [];
    let releaseLeaveA: (() => void) | null = null;
    vi.mocked(invoke).mockImplementation(async (command: string, args?: unknown) => {
      if (command === "overleaf_rt_connect") {
        return {
          publicId: "me",
          docs: [{ id: "doc-a", path: "a.tex" }, { id: "doc-b", path: "b.tex" }],
          entities: [],
          permission: "readAndWrite",
          trackChanges: false,
          userId: "me",
        };
      }
      if (command === "overleaf_rt_join_doc") {
        const { docId, fromVersion } = args as { docId: string; fromVersion: number | null };
        joinCalls.push({ docId, fromVersion });
        return {
          text: docId === "doc-a" ? "alpha" : "beta",
          version: 4,
          comments: [],
          changes: [],
          caughtUp: [],
          resumed: false,
        };
      }
      if (command === "overleaf_rt_leave_doc") {
        const { docId } = args as { docId: string };
        if (docId === "doc-a") {
          await new Promise<void>((resolve) => { releaseLeaveA = resolve; });
        }
        return null;
      }
      return [];
    });
    const store = createOverleafConnectionStore();
    const view = renderHook(
      ({ activeFile }) => useOverleafRealtime({
        store,
        enabled: true,
        documents: true,
        projectRoot: "/project",
        activeFile,
        onNotice: vi.fn(),
        onRemoteText: vi.fn(async () => true),
      }),
      { initialProps: { activeFile: "a.tex" } },
    );
    try {
      await waitFor(() => expect(view.result.current.liveFile).toBe(true));
      act(() => {
        view.result.current.reload();
      });
      await waitFor(() => expect(releaseLeaveA).not.toBeNull());
      // Switch away to cancel the reload join while overleaf_rt_leave_doc is still in flight.
      view.rerender({ activeFile: "b.tex" });
      await act(async () => {
        releaseLeaveA?.();
        await new Promise((resolve) => setTimeout(resolve, 0));
      });
      joinCalls.length = 0;
      view.rerender({ activeFile: "a.tex" });
      await waitFor(() => expect(joinCalls.some((c) => c.docId === "doc-a")).toBe(true));
      expect(joinCalls.find((c) => c.docId === "doc-a")?.fromVersion).toBeNull();
    } finally {
      view.unmount();
    }
  });


  it("does not resume realtime mid-promote when reviewMode stopConfirmedRevision fires", async () => {
    let releasePromote: (() => void) | null = null;
    let joinCalls = 0;
    const currentDisk = "old caption\nlocal edit";
    const hookRef: { current: reviewModeExtension.LocalMoveToOverleafHook | null } = { current: null };
    const hookSpy = vi.spyOn(reviewModeExtension, "setLocalMoveToOverleafHook").mockImplementation((hook) => {
      if (hook) hookRef.current = hook;
    });
    const baseInvoke = async (command: string) => {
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
      if (command === "review_mode_stop") return null;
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
        joinCalls += 1;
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
      localStorage.setItem("lattice.overleaf.held-agent-paths.v1:/project", JSON.stringify(["section.tex"]));
      view = renderHook(() => useOverleafWorkspace(fullDeps));
      await waitFor(() => expect(view!.result.current.overleafRealtime.status).toBe("live"));
      await waitFor(() => expect(hookRef.current?.enabled && hookRef.current?.available).toBe(true));
      const joinsBefore = joinCalls;
      await act(async () => {
        hookRef.current!.onMoveHunk(
          "section.tex",
          { from: 11, to: currentDisk.length, baseFrom: 11, baseTo: 11 },
          "old caption",
          currentDisk,
        );
      });
      await waitFor(() => expect(releasePromote).not.toBeNull());
      const revBefore = reviewMode.get().stopConfirmedRevision;
      await act(async () => {
        await reviewMode.stop();
      });
      expect(reviewMode.get().stopConfirmedRevision).toBeGreaterThan(revBefore);
      // Must NOT rejoin live OT while promote is still in flight.
      expect(joinCalls).toBe(joinsBefore);
      await act(async () => {
        releasePromote?.();
      });
      await waitFor(() => expect(joinCalls).toBeGreaterThan(joinsBefore));
    } finally {
      view?.unmount();
      hookSpy.mockRestore();
      localStorage.removeItem("lattice.overleaf.held-agent-paths.v1:/project");
      await reviewMode.stop();
    }
  });


  it("Track new edits only rolls back holds when pausePaths returns false", async () => {
    const chooseSpy = vi.spyOn(appUtils, "chooseAction").mockResolvedValue("alternative");
    let setSyncCalled = false;
    let stopCalled = false;
    const currentDisk = "old caption\nlocal edit";
    const baseInvoke = async (command: string, args?: unknown) => {
      if (command === "overleaf_link") {
        return {
          projectId: "ol-paper",
          projectName: "Paper",
          host: "https://www.overleaf.com",
          paused: false,
          syncVia: "rest",
          permission: "readAndWrite",
          syncTrackChanges: false,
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
      if (command === "review_mode_stop") {
        stopCalled = true;
        return null;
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
      if (command === "overleaf_rt_leave_doc") {
        const docId = (args as { docId?: string } | undefined)?.docId;
        if (docId === "section") throw new Error("leave failed");
        return null;
      }
      if (command === "overleaf_set_sync_track_changes") {
        setSyncCalled = true;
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
      expect(view!.result.current.blockedLivePathsCount).toBe(0);
      await act(async () => {
        await view!.result.current.toggleOverleafTrackChanges(true);
      });
      expect(setSyncCalled).toBe(false);
      expect(stopCalled).toBe(false);
      expect(localStorage.getItem("lattice.overleaf.unpromoted-paths.v1:/project")).toBeNull();
      expect(localStorage.getItem("lattice.overleaf.held-agent-paths.v1:/project")).toBeNull();
      expect(localStorage.getItem("lattice.overleaf.hold-base-fingerprints.v1:/project")).toBeNull();
      expect(view!.result.current.blockedLivePathsCount).toBe(0);
    } finally {
      view?.unmount();
      chooseSpy.mockRestore();
      localStorage.removeItem("lattice.overleaf.held-agent-paths.v1:/project");
      localStorage.removeItem("lattice.overleaf.unpromoted-paths.v1:/project");
      localStorage.removeItem("lattice.overleaf.hold-base-fingerprints.v1:/project");
      await reviewMode.stop();
    }
  });


  it("toggleOverleafTrackChanges(true) stops review mode it started when setSyncEnabled fails", async () => {
    let stopCalled = false;
    let startCalled = false;
    const baseInvoke = async (command: string) => {
      if (command === "overleaf_link") {
        return {
          projectId: "ol-paper",
          projectName: "Paper",
          host: "https://www.overleaf.com",
          paused: false,
          syncVia: "rest",
          permission: "readAndWrite",
          syncTrackChanges: false,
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
      if (command === "review_mode_load") return null;
      if (command === "review_mode_start") {
        startCalled = true;
        return { startedAt: "t2", bases: { "section.tex": "hello" }, excluded: [] };
      }
      if (command === "review_mode_stop") {
        stopCalled = true;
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
        return { text: "hello", version: 1, comments: [], changes: [], caughtUp: [], resumed: false };
      }
      if (command === "overleaf_set_sync_track_changes") {
        throw new Error("disk full");
      }
      return [];
    };
    const { deps } = remoteFixture();
    deps.sourceRef.current = deps.savedSourceRef.current = "hello";
    const project = {
      root: "/project",
      files: [],
      manifest: { schemaVersion: 1, projectId: "paper", name: "Paper", rootDocuments: [], primaryBibliography: "references.bib", trusted: false },
    };
    const fullDeps: OverleafWorkspaceDeps = {
      ...deps,
      project,
      activeFile: "section.tex",
      source: "hello",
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
      await expect(act(async () => {
        await view!.result.current.toggleOverleafTrackChanges(true);
      })).rejects.toThrow("disk full");
      expect(startCalled).toBe(true);
      expect(stopCalled).toBe(true);
      expect(reviewMode.get().active).toBe(false);
      expect(localStorage.getItem("lattice.overleaf.hold-base-fingerprints.v1:/project")).toBeNull();
      expect(view!.result.current.blockedLivePathsCount).toBe(0);
    } finally {
      view?.unmount();
      localStorage.removeItem("lattice.overleaf.hold-base-fingerprints.v1:/project");
      await reviewMode.stop();
    }
  });


  it("pausePaths awaits an in-flight overleaf_rt_join_doc and its cancellation leave before resolving", async () => {
    let releaseJoin: ((doc: { text: string; version: number; comments: []; changes: []; caughtUp: []; resumed: boolean }) => void) | null = null;
    let releaseCancelLeave: (() => void) | null = null;
    const baseInvoke = async (command: string, args?: unknown) => {
      if (command === "overleaf_link") {
        return {
          projectId: "ol-paper",
          projectName: "Paper",
          host: "https://www.overleaf.com",
          paused: false,
          syncVia: "rest",
          permission: "readAndWrite",
          syncTrackChanges: false,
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
        return new Promise((resolve) => { releaseJoin = resolve; });
      }
      if (command === "overleaf_rt_leave_doc") {
        const checkpoint = (args as { checkpoint?: unknown } | undefined)?.checkpoint;
        if (checkpoint === null) {
          await new Promise<void>((resolve) => { releaseCancelLeave = resolve; });
        }
        return null;
      }
      return [];
    };
    const { deps } = remoteFixture();
    deps.sourceRef.current = deps.savedSourceRef.current = "hello";
    const project = {
      root: "/project",
      files: [],
      manifest: { schemaVersion: 1, projectId: "paper", name: "Paper", rootDocuments: [], primaryBibliography: "references.bib", trusted: false },
    };
    const fullDeps: OverleafWorkspaceDeps = {
      ...deps,
      project,
      activeFile: "section.tex",
      source: "hello",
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
      localStorage.setItem("lattice.overleaf.sync-mode.v1", "live");
      view = renderHook(() => useOverleafWorkspace(fullDeps));
      await waitFor(() => expect(releaseJoin).not.toBeNull());
      let settled = false;
      let pausePromise!: Promise<boolean>;
      await act(async () => {
        pausePromise = view!.result.current.overleafRealtime.pausePaths(["section.tex"]).then((ok) => {
          settled = true;
          return ok;
        });
      });
      await Promise.resolve();
      expect(settled).toBe(false);
      await act(async () => {
        releaseJoin?.({ text: "hello", version: 2, comments: [], changes: [], caughtUp: [], resumed: false });
      });
      await waitFor(() => expect(releaseCancelLeave).not.toBeNull());
      expect(settled).toBe(false);
      let ok = false;
      await act(async () => {
        releaseCancelLeave?.();
        ok = await pausePromise;
      });
      expect(ok).toBe(true);
    } finally {
      view?.unmount();
    }
  });
});
