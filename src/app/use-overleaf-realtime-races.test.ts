import { act, cleanup, renderHook, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import * as notify from "./notify";
import { useOverleafWorkspace, type OverleafWorkspaceDeps } from "./use-overleaf-workspace";
import { remoteFixture } from "./use-overleaf-workspace.test-helpers";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn(async () => () => undefined) }));
afterEach(() => {
  cleanup();
  vi.mocked(invoke).mockReset();
  localStorage.clear();
});
describe("Overleaf realtime join and leave races", () => {
  it("pausePaths returns false when a cancellation overleaf_rt_leave_doc rejects and keeps retrying on subsequent pausePaths", async () => {
    let releaseJoin: ((doc: { text: string; version: number; comments: []; changes: []; caughtUp: []; resumed: boolean }) => void) | null = null;
    let shouldFailCancelLeave = true;
    const noticeSpy = vi.spyOn(notify, "showNotice");
    const seenReceipts = new Map<string, string>();
    const leaveCalls: { docId: string; receipt: string }[] = [];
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
        const { docId, receipt } = args as { docId: string; receipt: string };
        seenReceipts.set(docId, receipt);
        return new Promise((resolve) => { releaseJoin = resolve; });
      }
      if (command === "overleaf_rt_leave_doc") {
        const { docId, receipt, checkpoint } = args as { docId: string; receipt: string; checkpoint?: unknown };
        leaveCalls.push({ docId, receipt });
        if (checkpoint === null && shouldFailCancelLeave) throw new Error("leave failed");
        if (seenReceipts.get(docId) === receipt) seenReceipts.delete(docId);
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
      let pausePromise!: Promise<boolean>;
      await act(async () => {
        pausePromise = view!.result.current.overleafRealtime.pausePaths(["section.tex"]);
      });
      let ok = true;
      await act(async () => {
        releaseJoin?.({ text: "hello", version: 2, comments: [], changes: [], caughtUp: [], resumed: false });
        ok = await pausePromise;
      });
      expect(ok).toBe(false);
      expect(noticeSpy.mock.calls.some(([m]) => String(m).includes("leave failed"))).toBe(true);
      expect(seenReceipts.has("section")).toBe(true);

      // Second pausePaths while cancel-leave still fails MUST return false and retry the leave.
      let okSecond = true;
      await act(async () => {
        okSecond = await view!.result.current.overleafRealtime.pausePaths(["section.tex"]);
      });
      expect(okSecond).toBe(false);
      expect(leaveCalls.length).toBeGreaterThanOrEqual(2);

      // Once Rust leave succeeds, pausePaths clears pendingCancelLeaves and returns true.
      shouldFailCancelLeave = false;
      let okThird = false;
      await act(async () => {
        okThird = await view!.result.current.overleafRealtime.pausePaths(["section.tex"]);
      });
      expect(okThird).toBe(true);
      expect(seenReceipts.has("section")).toBe(false);
    } finally {
      view?.unmount();
      noticeSpy.mockRestore();
    }
  });


  it("serializes overlapping joins for the same doc id and validates leave receipts", async () => {
    const joins: { docId: string; receipt: string; resolve: (doc: { text: string; version: number; comments: []; changes: []; caughtUp: []; resumed: boolean }) => void }[] = [];
    const activeReceipts = new Map<string, string>();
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
          docs: [{ id: "section", path: "section.tex" }, { id: "other", path: "other.tex" }],
          entities: [],
          permission: "readAndWrite",
          trackChanges: false,
          userId: "me",
        };
      }
      if (command === "overleaf_rt_join_doc") {
        const { docId, receipt } = args as { docId: string; receipt: string };
        activeReceipts.set(docId, receipt);
        return new Promise((resolve) => { joins.push({ docId, receipt, resolve }); });
      }
      if (command === "overleaf_rt_leave_doc") {
        const { docId, receipt } = args as { docId: string; receipt: string };
        if (activeReceipts.get(docId) !== receipt) {
          throw new Error("The Overleaf document ownership changed before it could be released.");
        }
        activeReceipts.delete(docId);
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
    const makeDeps = (activeFile: string): OverleafWorkspaceDeps => ({
      ...baseDeps,
      activeFile,
    });
    const baseDeps: OverleafWorkspaceDeps = {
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
    let view: ReturnType<typeof renderHook<ReturnType<typeof useOverleafWorkspace>, { file: string }>> | undefined;
    try {
      vi.mocked(invoke).mockImplementation(baseInvoke as typeof invoke);
      localStorage.setItem("lattice.overleaf.sync-mode.v1", "live");
      view = renderHook(({ file }) => useOverleafWorkspace(makeDeps(file)), { initialProps: { file: "section.tex" } });
      await waitFor(() => expect(joins.length).toBe(1));
      view.rerender({ file: "other.tex" });
      await waitFor(() => expect(joins.length).toBe(2));
      view.rerender({ file: "section.tex" });
      // Wait briefly to prove Join 2 for "section" does NOT dispatch concurrently with Join 1.
      await new Promise((r) => setTimeout(r, 15));
      expect(joins.filter((j) => j.docId === "section").length).toBe(1);
      let settled = false;
      let pausePromise!: Promise<boolean>;
      await act(async () => {
        pausePromise = view!.result.current.overleafRealtime.pausePaths(["section.tex"]).then((ok) => {
          settled = true;
          return ok;
        });
      });
      expect(settled).toBe(false);
      await act(async () => {
        joins[0]!.resolve({ text: "hello", version: 1, comments: [], changes: [], caughtUp: [], resumed: false });
        joins[1]!.resolve({ text: "other", version: 1, comments: [], changes: [], caughtUp: [], resumed: false });
      });
      const ok = await pausePromise;
      expect(ok).toBe(true);
      expect(activeReceipts.has("section")).toBe(false);
    } finally {
      view?.unmount();
    }
  });


  it("cancelled joinTask updates existing document proof.receipt so subsequent pausePaths succeeds", async () => {
    const joins: { docId: string; receipt: string; resolve: (doc: { text: string; version: number; comments: []; changes: []; caughtUp: []; resumed: boolean }) => void }[] = [];
    const leaveReceipts: Array<{ docId: string; receipt: string; checkpoint: unknown }> = [];
    const activeReceipts = new Map<string, string>();
    let failNextLeave = true;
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
          docs: [{ id: "section", path: "section.tex" }, { id: "other", path: "other.tex" }],
          entities: [],
          permission: "readAndWrite",
          trackChanges: false,
          userId: "me",
        };
      }
      if (command === "overleaf_rt_join_doc") {
        const { docId, receipt } = args as { docId: string; receipt: string };
        activeReceipts.set(docId, receipt);
        if (joins.length === 0) {
          joins.push({ docId, receipt, resolve: () => {} });
          return { text: "hello", version: 1, comments: [], changes: [], caughtUp: [], resumed: false };
        }
        return new Promise((resolve) => { joins.push({ docId, receipt, resolve }); });
      }
      if (command === "overleaf_rt_leave_doc") {
        const { docId, receipt, checkpoint } = args as { docId: string; receipt: string; checkpoint: unknown };
        leaveReceipts.push({ docId, receipt, checkpoint });
        if (failNextLeave && docId === "section") {
          failNextLeave = false;
          throw new Error("transient leave failure");
        }
        if (activeReceipts.get(docId) !== receipt) {
          throw new Error("The Overleaf document ownership changed before it could be released.");
        }
        activeReceipts.delete(docId);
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
    const baseDeps: OverleafWorkspaceDeps = {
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
    let view: ReturnType<typeof renderHook<ReturnType<typeof useOverleafWorkspace>, { file: string }>> | undefined;
    try {
      vi.mocked(invoke).mockImplementation(baseInvoke as typeof invoke);
      localStorage.setItem("lattice.overleaf.sync-mode.v1", "live");
      view = renderHook(({ file }) => useOverleafWorkspace({ ...baseDeps, activeFile: file }), { initialProps: { file: "section.tex" } });
      await waitFor(() => expect(view!.result.current.overleafRealtime.liveFile).toBe(true));
      // Switch away so initial release(R0) fails and leaves `section` owned in `documents.current`.
      view.rerender({ file: "other.tex" });
      await waitFor(() => expect(joins.length).toBe(2));
      const r0 = activeReceipts.get("section");
      expect(r0).toBeTruthy();
      await act(async () => {
        joins[1]!.resolve({ text: "other", version: 1, comments: [], changes: [], caughtUp: [], resumed: false });
      });
      // Switch back to `section.tex` so a second join(R1) is genuinely in flight while `section` still holds R0.
      view.rerender({ file: "section.tex" });
      await waitFor(() => expect(joins.filter((j) => j.docId === "section").length).toBe(2));
      const sectionJoin2 = joins.filter((j) => j.docId === "section")[1]!;
      const r1 = sectionJoin2.receipt;
      expect(r1).not.toBe(r0);
      // Pause while join(R1) is pending: cancels join(R1), waits for it, then releases using R1.
      let pausePromise!: Promise<boolean>;
      act(() => {
        pausePromise = view!.result.current.overleafRealtime.pausePaths(["section.tex"]);
      });
      await act(async () => {
        sectionJoin2.resolve({ text: "hello", version: 1, comments: [], changes: [], caughtUp: [], resumed: true });
      });
      const pauseOk = await act(async () => pausePromise);
      expect(pauseOk).toBe(true);
      expect(leaveReceipts.some((c) => c.docId === "section" && c.receipt === r1)).toBe(true);
      expect(activeReceipts.has("section")).toBe(false);
    } finally {
      view?.unmount();
    }
  });


  it("release(R0) racing with join(R1) keeps ownership and retries pausePaths with R1 on both rejection and idempotent resolution", async () => {
    for (const leaveR0Outcome of ["reject", "resolve"] as const) {
      const joins: Array<{ docId: string; receipt: string; resolve: (doc: { text: string; version: number; comments: []; changes: []; caughtUp: []; resumed: boolean }) => void }> = [];
      const leaves: Array<{ docId: string; receipt: string; resolve: () => void; reject: (err: Error) => void }> = [];
      const activeReceipts = new Map<string, string>();
      let sectionLeaveAttempts = 0;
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
            docs: [{ id: "section", path: "section.tex" }, { id: "other", path: "other.tex" }],
            entities: [],
            permission: "readAndWrite",
            trackChanges: false,
            userId: "me",
          };
        }
        if (command === "overleaf_rt_join_doc") {
          const { docId, receipt } = args as { docId: string; receipt: string };
          activeReceipts.set(docId, receipt);
          if (joins.length === 0) {
            joins.push({ docId, receipt, resolve: () => {} });
            return { text: "hello", version: 1, comments: [], changes: [], caughtUp: [], resumed: false };
          }
          return new Promise((resolve) => { joins.push({ docId, receipt, resolve }); });
        }
        if (command === "overleaf_rt_leave_doc") {
          const { docId, receipt } = args as { docId: string; receipt: string };
          if (docId === "section") {
            sectionLeaveAttempts += 1;
            if (sectionLeaveAttempts === 1) {
              throw new Error("transient leave failure");
            }
            if (sectionLeaveAttempts === 2) {
              return new Promise<null>((resolve, reject) => {
                leaves.push({ docId, receipt, resolve: () => resolve(null), reject });
              });
            }
          }
          if (activeReceipts.get(docId) !== receipt) {
            throw new Error("receipt mismatch");
          }
          activeReceipts.delete(docId);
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
      const baseDeps: OverleafWorkspaceDeps = {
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
      let view: ReturnType<typeof renderHook<ReturnType<typeof useOverleafWorkspace>, { file: string }>> | undefined;
      try {
        vi.mocked(invoke).mockImplementation(baseInvoke as typeof invoke);
        localStorage.setItem("lattice.overleaf.sync-mode.v1", "live");
        view = renderHook(({ file }) => useOverleafWorkspace({ ...baseDeps, activeFile: file }), { initialProps: { file: "section.tex" } });
        await waitFor(() => expect(view!.result.current.overleafRealtime.liveFile).toBe(true));
        view.rerender({ file: "other.tex" });
        await waitFor(() => expect(joins.length).toBe(2));
        await act(async () => {
          joins[1]!.resolve({ text: "other", version: 1, comments: [], changes: [], caughtUp: [], resumed: false });
        });
        view.rerender({ file: "section.tex" });
        await waitFor(() => expect(joins.filter((j) => j.docId === "section").length).toBe(2));
        const sectionJoin2 = joins.filter((j) => j.docId === "section")[1]!;
        const r1 = sectionJoin2.receipt;

        let pausePromise!: Promise<boolean>;
        // Trigger leaveProject() while join(R1) is pending so release(R0) starts concurrently with join(R1).
        void view!.result.current.overleafRealtime.leaveProject();
        await waitFor(() => expect(leaves.length).toBe(1));
        act(() => {
          pausePromise = view!.result.current.overleafRealtime.pausePaths(["section.tex"]);
        });
        // Resolve join(R1) BEFORE leave(R0) settles, updating proofOf(doc).receipt to R1.
        await act(async () => {
          sectionJoin2.resolve({ text: "hello", version: 1, comments: [], changes: [], caughtUp: [], resumed: true });
        });
        // Now settle stale leave(R0) with reject or idempotent resolve.
        await act(async () => {
          if (leaveR0Outcome === "reject") leaves[0]!.reject(new Error("receipt mismatch"));
          else leaves[0]!.resolve();
        });
        const pauseOk = await act(async () => pausePromise);
        expect(pauseOk).toBe(true);
        expect(activeReceipts.has("section")).toBe(false);
        expect(sectionLeaveAttempts).toBe(3);
        expect(r1).toBeTruthy();
      } finally {
        view?.unmount();
      }
    }
  });


  it("reconcileUnknown cancel-leaves with checkpoint null when doc is released mid-reconcile", async () => {
    const listeners = new Map<string, Array<(event: { payload: unknown }) => void>>();
    vi.mocked(listen).mockImplementation(async (eventName, handler) => {
      const list = listeners.get(eventName) ?? [];
      list.push(handler as (event: { payload: unknown }) => void);
      listeners.set(eventName, list);
      return () => {
        const current = listeners.get(eventName);
        if (!current) return;
        const idx = current.indexOf(handler as (event: { payload: unknown }) => void);
        if (idx >= 0) current.splice(idx, 1);
      };
    });
    const joins: Array<{ docId: string; receipt: string; resolve: (doc: { text: string; version: number; comments: []; changes: []; caughtUp: []; resumed: boolean }) => void }> = [];
    const leaves: Array<{ docId: string; receipt: string; checkpoint: unknown }> = [];
    const activeReceipts = new Map<string, string>();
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
        const { docId, receipt } = args as { docId: string; receipt: string };
        activeReceipts.set(docId, receipt);
        if (joins.length === 0) {
          joins.push({ docId, receipt, resolve: () => {} });
          return { text: "hello", version: 1, comments: [], changes: [], caughtUp: [], resumed: false };
        }
        return new Promise((resolve) => { joins.push({ docId, receipt, resolve }); });
      }
      if (command === "overleaf_rt_send_ops") {
        throw new Error("lost ack");
      }
      if (command === "overleaf_rt_leave_doc") {
        const { docId, receipt, checkpoint } = args as { docId: string; receipt: string; checkpoint: unknown };
        leaves.push({ docId, receipt, checkpoint });
        if (checkpoint === null || activeReceipts.get(docId) === receipt) {
          activeReceipts.delete(docId);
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
    const baseDeps: OverleafWorkspaceDeps = {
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
    let view: ReturnType<typeof renderHook<ReturnType<typeof useOverleafWorkspace>, { file: string }>> | undefined;
    try {
      vi.mocked(invoke).mockImplementation(baseInvoke as typeof invoke);
      localStorage.setItem("lattice.overleaf.sync-mode.v1", "live");
      view = renderHook(({ file }) => useOverleafWorkspace({ ...baseDeps, activeFile: file }), { initialProps: { file: "section.tex" } });
      await waitFor(() => expect(view!.result.current.overleafRealtime.liveFile).toBe(true));

      // Trigger a send whose ack fails, which starts reconcileUnknown (joins[1]).
      act(() => {
        view!.result.current.overleafRealtime.pushLocal("hello world");
      });
      await waitFor(() => expect(joins.length).toBe(2), { timeout: 2000 });
      const reconcileJoin = joins[1]!;

      // Start pausePaths while reconcileJoin is still pending (calls stopDocument so docId becomes null).
      let pauseResolved = false;
      let pausePromise!: Promise<boolean>;
      act(() => {
        pausePromise = view!.result.current.overleafRealtime.pausePaths(["section.tex"]).then((ok) => {
          pauseResolved = true;
          return ok;
        });
      });
      await Promise.resolve();
      expect(pauseResolved).toBe(false);

      // Deliver the missing docAck while reconcileJoin is still pending; release(R0) drops `doc` from documents.current.
      await act(async () => {
        for (const handler of listeners.get("overleaf-realtime") ?? []) {
          handler({
            payload: { projectRoot: "/project", type: "docAck", docId: "section", version: 2 },
          });
        }
      });
      await waitFor(() => expect(leaves.some((l) => l.docId === "section" && l.checkpoint !== null)).toBe(true));
      expect(pauseResolved).toBe(false);

      // Now resolve reconcileJoin: `currentDoc` is gone, so reconcileUnknown must cancel-leave with checkpoint: null.
      await act(async () => {
        reconcileJoin.resolve({ text: "hello world", version: 2, comments: [], changes: [], caughtUp: [], resumed: true });
      });
      const pauseOk = await act(async () => pausePromise);
      expect(pauseResolved).toBe(true);
      expect(pauseOk).toBe(true);
      expect(leaves.some((l) => l.docId === "section" && l.receipt === reconcileJoin.receipt && l.checkpoint === null)).toBe(true);
      expect(activeReceipts.has("section")).toBe(false);
    } finally {
      view?.unmount();
      vi.mocked(listen).mockImplementation(async () => () => undefined);
    }
  });
});
