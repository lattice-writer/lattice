import { useCallback, useEffect, useLayoutEffect, useMemo, useReducer, useRef, useSyncExternalStore, type RefObject } from "react";
import { useLingui } from "@lingui/react/macro";
import { invoke } from "@tauri-apps/api/core";
import { logAction } from "../telemetry/app-notify";
import { diagnosticInvoke } from "../telemetry/diagnostic-request";
import { showNotice, showWarning } from "./notify";
import { clearTimer, restartTimer, visibleInterval } from "./effect-helpers";
import { minimumSyncGap, startOverleafLivePoll } from "./overleaf-live-poll";
import { useLatestRef } from "../hooks/use-latest-ref";
import { useStoreSlice } from "../hooks/use-store-slice";
import { useSharedSetting } from "../settings/shared-setting";
import { isWholeFileEditorPath, toMessage } from "../app-utils";
import { useOverleafRemoteDeletes } from "./use-overleaf-remote-deletes";
import { onOverleafEvent } from "../overleaf/overleaf-realtime-listen";
import {
  bridgeFields, createOverleafConnectionStore, type OverleafConnectionStore,
} from "../overleaf/overleaf-connection-store";
import { overleafRemoteDeletePolicy, overleafSyncModeSetting } from "../overleaf/overleaf-sync-settings";
import { useOverleafRealtime } from "../overleaf/use-overleaf-realtime";
import { isOverleafProjectRefusal, OVERLEAF_REFUSAL_RETRIES } from "../overleaf/overleaf-realtime-model";
import { isOverleafSignedOut, isTransientOverleafTransportFailure } from "./overleaf-sync-failures";
import { useOverleafChat } from "../overleaf/use-overleaf-chat";
import { useOverleafPresence, type PresenceUser } from "../overleaf/use-overleaf-presence";
import { useOverleafComments } from "../overleaf/use-overleaf-comments";
import { useOverleafTrackChanges } from "../overleaf/use-overleaf-track-changes";
import { useOverleafTrackChangesAvailability } from "../overleaf/use-overleaf-track-changes-availability";
import { removeOverleafSyncedPaths } from "../history/review-mode-extension";
import { collabPeopleHues, peopleHuesFromKey, peopleHuesKey } from "../overleaf/overleaf-collab-people";
import { projectOverleafEditorComments } from "../overleaf/overleaf-editor-comments";
import { type PresenceCursor } from "../overleaf/overleaf-editor-extensions";
import { AUTO_COMMIT_MESSAGES } from "../history/version-messages";
import { reviewMode } from "../history/review-mode-store";
import { applyOverleafRemoteText } from "./overleaf-remote-text";
import type { AcceptExpectation } from "./use-document-store";
import type {
  AssetPreview, BuildResult, EditorPosition, OpenProjectFile, OverleafProbe,
  OverleafSyncResult, PaperSummary, ProjectSnapshot, RefreshProject,
} from "../app-types";
import { SYNC_OPERATION } from "../telemetry/app-log-export";
import { overleafSyncWarnings } from "./overleaf-sync-warnings";
import { conflictOpener, reportSyncOutcome } from "./overleaf-sync-outcome";
import { overleafSyncSummary } from "./overleaf-sync-summary";
import { unsettledPaths } from "./overleaf-sync-unsettled";
import { useBuildAutoversion } from "./use-build-autoversion";
import { useOverleafLinkState } from "./use-overleaf-link";
import { useOverleafReviewHolds } from "./use-overleaf-review-holds";

type OverleafSyncOptions = {
  auto?: boolean;
  observedRemoteVersion?: number | null;
  /** Whole-file editors normally stay protected; these paths are ready to flush. */
  includeWholeFilePaths?: readonly string[];
};

/** Quiet time after a save before local work is pushed up. */
const OVERLEAF_PUSH_DEBOUNCE_MS = 2_500;
/** Let editor cleanup writes settle before syncing a file that just became inactive. */
const OVERLEAF_WHOLE_FILE_SETTLE_MS = 1_000;
/** A long quiet edit still gets a durable remote checkpoint. */
const OVERLEAF_WHOLE_FILE_IDLE_MS = 60_000;

/**
 * Everything the Overleaf bridge borrows from App. App owns the three sync-gate
 * refs because its project transitions, declared long before this hook runs,
 * must be able to wait a sync out.
 */
export type OverleafWorkspaceDeps = {
  project: ProjectSnapshot | null;
  projectRef: RefObject<ProjectSnapshot | null>;
  projectOperationGenerationRef: RefObject<number>;
  activeFile: string;
  activeFileRef: RefObject<string>;
  activePaper: PaperSummary | null;
  activeAsset: AssetPreview | null;
  source: string;
  sourceRef: RefObject<string>;
  savedSourceRef: RefObject<string>;
  accept: (path: string, content: string, expect: "clean" | AcceptExpectation) => boolean;
  editorPosition: EditorPosition | null;
  editorPositionRef: RefObject<EditorPosition | null>;
  build: BuildResult | null;
  saveGeneration: number;
  savedPathsRef: RefObject<Set<string>>;
  wholeFileEditingPaths: readonly string[];
  wholeFileDraftPaths: readonly string[];
  save: () => Promise<boolean>;
  compile: () => Promise<void>;
  loadFile: (path: string, options?: {
    restoreView?: boolean; expectedProjectRoot?: string; projectGeneration?: number; canCommit?: () => boolean;
  }) => Promise<boolean>;
  refreshProject: RefreshProject;
  openProjectFile: OpenProjectFile;
  overleafSyncingRef: RefObject<boolean>;
  overleafSyncSettledRef: RefObject<Promise<void> | null>;
  resolveOverleafSyncRef: RefObject<(() => void) | null>;
  openOverleafSettingsRef: RefObject<() => void>;
};

export function useOverleafWorkspace(deps: OverleafWorkspaceDeps) {
  const {
    project, projectRef, projectOperationGenerationRef, activeFile, activeFileRef, activePaper, activeAsset,
    source, sourceRef, savedSourceRef, accept, editorPosition, editorPositionRef, build,
    saveGeneration, savedPathsRef, wholeFileEditingPaths, wholeFileDraftPaths, save, compile, loadFile, refreshProject, openProjectFile,
    overleafSyncingRef, overleafSyncSettledRef, resolveOverleafSyncRef, openOverleafSettingsRef,
  } = deps;
  const { t } = useLingui();

  const [overleafStore] = useReducer(keepStore, null, createOverleafConnectionStore);
  const {
    linkFor: overleafLinkFor, syncing: overleafSyncing, remoteChanges: overleafRemoteChanges,
    pickerOpen: overleafPickerOpen, reviewOpen: overleafReviewOpen, collabOpen: overleafCollabOpen,
    collabTab: overleafCollabTab, conflictPath, selfId: overleafSelfId, docPaths: overleafDocPaths,
  } = useStoreSlice(overleafStore, bridgeFields);
  const [overleafSyncMode] = useSharedSetting(overleafSyncModeSetting);
  const {
    setLinkFor: setOverleafLinkFor, setSyncing: setOverleafSyncing, setRemoteChanges: setOverleafRemoteChanges,
    setPickerOpen: setOverleafPickerOpen, setReviewOpen: setOverleafReviewOpen, setCollabOpen: setOverleafCollabOpen,
    setCollabTab: setOverleafCollabTab, setConflictPath, noteChannelEvent, forgetChannel,
  } = overleafStore.getState();

  const overleafLinkLoadGenerationRef = useRef(0);
  const mountedRef = useRef(true);

  const currentOverleafLink = overleafLinkFor?.root === project?.root ? overleafLinkFor : null;
  const overleafLink = currentOverleafLink?.active ? currentOverleafLink.link : null;
  const overleafProjectLinked = currentOverleafLink !== null;
  const overleafStartupCheckedRoot = useRef<string | null>(null);
  const overleafSyncRef = useRef<(options?: OverleafSyncOptions) => Promise<void>>(async () => {});
  const overleafTransportRetryRef = useRef(false);
  const overleafRefusalsRef = useRef(0);
  const externalChangesRef = useRef(new Map<string, symbol>());
  const blockedLivePathsRef = useRef(new Set<string>());
  const promotingPathsRef = useRef(new Map<string, symbol>());
  const pausedForTogglePathsRef = useRef(new Set<string>());
  const enablingTrackChangesRef = useRef(false);
  const togglingTrackChangesRef = useRef<symbol | null>(null);
  const overleafLinkLoadedRootRef = useRef<string | null>(null);
  const pendingPreLinkPathsRef = useRef(new Set<string>());
  const prevLinkKeyRef = useRef<string | null>(null);
  const resumeRealtimePathsRef = useRef<(paths: readonly string[], options?: { forceFullJoin?: boolean }) => void>(() => {});
  const suspendRealtimePathsRef = useRef<(paths: readonly string[]) => void>(() => {});
  const pauseRealtimePathsRef = useRef<(paths: readonly string[]) => Promise<boolean>>(async () => true);
  const invalidateParkedProofsRef = useRef<(paths: readonly string[]) => void>(() => {});
  const hasInFlightRealtimeOpRef = useRef<(path: string) => boolean>(() => false);
  const oweSyncRef = useRef<(paths: Iterable<string>) => void>(() => {});
  const holdPendingPreLinkRef = useRef<(root: string, pending: readonly string[]) => void>(() => {});
  const resetHoldsRef = useRef<() => void>(() => {});
  const hydrateHoldsRef = useRef<(root: string) => void>(() => {});
  const overleafLivePathsRef = useRef<string[]>([]);
  const wholeFileEditingPathsRef = useLatestRef(wholeFileEditingPaths);
  const wholeFileDraftPathsRef = useLatestRef(wholeFileDraftPaths);
  const deferredWholeFilePathsRef = useRef(new Set<string>());
  const wholeFileIdleTimerRef = useRef<number | null>(null);
  const wholeFileBoundaryTimerRef = useRef<number | null>(null);
  const wholeFileBoundaryPathsRef = useRef(new Set<string>());
  const flushDeferredWholeFileSyncRef = useRef<(paths?: readonly string[]) => Promise<void>>(async () => {});
  const overleafChannelLiveRef = useRef(false);
  const overleafEntitiesRef = useRef<Map<string, { id: string; kind: string }>>(new Map());
  const lastAutoSyncRef = useRef(0);

  const autoSync = useCallback((options: Omit<OverleafSyncOptions, "auto"> = {}) => {
    if (promotingPathsRef.current.size > 0 || togglingTrackChangesRef.current !== null) return Promise.resolve();
    lastAutoSyncRef.current = Date.now();
    return overleafSyncRef.current({ auto: true, ...options });
  }, []);
  const projectGuard = useCallback((root: string, generation: number) => () => (
    projectOperationGenerationRef.current === generation && projectRef.current?.root === root
  ), [projectOperationGenerationRef, projectRef]);
  const holdSyncGate = useCallback(() => {
    overleafSyncingRef.current = true;
    setOverleafSyncing(true);
    overleafSyncSettledRef.current = new Promise<void>((resolve) => { resolveOverleafSyncRef.current = resolve; });
    return () => {
      overleafSyncingRef.current = false;
      setOverleafSyncing(false);
      const settle = resolveOverleafSyncRef.current;
      resolveOverleafSyncRef.current = null;
      overleafSyncSettledRef.current = null;
      settle?.();
    };
  }, [overleafSyncSettledRef, overleafSyncingRef, resolveOverleafSyncRef, setOverleafSyncing]);

  const currentOverleafLivePaths = useCallback((includeWholeFilePaths: readonly string[] = []) => {
    const included = new Set(includeWholeFilePaths);
    const drafts = new Set(wholeFileDraftPathsRef.current);
    return Array.from(new Set([
      ...overleafLivePathsRef.current,
      ...blockedLivePathsRef.current,
      ...promotingPathsRef.current.keys(),
      ...pausedForTogglePathsRef.current,
      ...wholeFileEditingPathsRef.current.filter((path) => !included.has(path) || drafts.has(path)),
    ]));
  }, [wholeFileDraftPathsRef, wholeFileEditingPathsRef]);

  const captureSavedPaths = useCallback(() => {
    const paths = Array.from(savedPathsRef.current);
    savedPathsRef.current.clear();
    for (const path of paths.filter(isWholeFileEditorPath)) deferredWholeFilePathsRef.current.add(path);
    return paths;
  }, [savedPathsRef]);

  const { meta, refreshOverleafLink, publishProjectToOverleaf, openCurrentOverleafProject } = useOverleafLinkState({
    project, projectRef, projectOperationGenerationRef, overleafSyncingRef, mountedRef,
    overleafLinkLoadGenerationRef, overleafLinkLoadedRootRef, pendingPreLinkPathsRef, prevLinkKeyRef,
    holdPendingPreLinkRef, setOverleafLinkFor, overleafLink, save, holdSyncGate, projectGuard,
  });

  const settleRemoteDeletes = useOverleafRemoteDeletes(overleafRemoteDeletePolicy, overleafEntitiesRef, projectGuard);

  const runOverleafSync = useCallback(async (options?: OverleafSyncOptions) => {
    if (!project || overleafSyncingRef.current) return;
    if (promotingPathsRef.current.size > 0 || togglingTrackChangesRef.current !== null) {
      if (!options?.auto) showNotice(t`Waiting for Track changes edits to finish moving to Overleaf.`);
      return;
    }
    const syncRoot = project.root;
    const syncGeneration = projectOperationGenerationRef.current;
    const stillCurrent = projectGuard(syncRoot, syncGeneration);
    const release = holdSyncGate();
    const trace = logAction("Overleaf", t`Sync`, options?.auto ? t`automatic` : t`requested`, SYNC_OPERATION);
    const hadUnsavedEdits = sourceRef.current !== savedSourceRef.current;
    try {
      if (!(await save())) return;
      if (!stillCurrent()) return;
      const reviewed = await reviewMode.beforeSync();
      if (!stillCurrent()) return;
      const livePaths = currentOverleafLivePaths(options?.auto ? options.includeWholeFilePaths : wholeFileEditingPathsRef.current);
      const externalBatch = new Map(externalChangesRef.current);
      const result = await diagnosticInvoke<OverleafSyncResult>("overleaf_sync", {
        projectRoot: syncRoot,
        live: livePaths,
        observedRemoteVersion: options?.observedRemoteVersion ?? null,
      }, { operationId: trace.id });
      if (!stillCurrent()) return;
      overleafTransportRetryRef.current = false;
      overleafRefusalsRef.current = 0;
      trace.enrich({
        automatic: options?.auto === true, pulled: result.pulled.length, pushed: result.pushed.length,
        merged: result.merged.length, conflicts: result.conflicts.length, deleted_local: result.deletedLocal.length,
        read_only: result.readOnly === true,
      });
      if (result.editedDuringSync?.length) oweSyncRef.current(result.editedDuringSync);
      for (const path of deferredWholeFilePathsRef.current) {
        if (!livePaths.includes(path)) deferredWholeFilePathsRef.current.delete(path);
      }
      if (result.automaticRemoteDeletes?.length && !result.readOnly) {
        await settleRemoteDeletes(result.automaticRemoteDeletes, syncRoot, syncGeneration, true);
        if (!stillCurrent()) return;
      }
      if (result.skippedRemoteDeletes.length) {
        await settleRemoteDeletes(result.skippedRemoteDeletes, syncRoot, syncGeneration);
        if (!stillCurrent()) return;
      }
      const openConflict = conflictOpener(stillCurrent, openProjectFile);
      for (const { message, action } of overleafSyncWarnings(result, openConflict)) showWarning(message, "Overleaf", action);
      await reviewMode.afterSync(reviewed, [...result.pulled, ...result.merged]);
      const changedOnDisk = new Set([
        ...result.pulled,
        ...result.merged,
        ...result.conflicts.map((item) => item.path),
        ...[...externalBatch.keys()].filter((path) => !livePaths.includes(path)
          && !result.deletedLocal.includes(path) && !result.skippedRemoteDeletes.includes(path)),
      ]);
      if (!(await reportSyncOutcome({ result, projectRoot: syncRoot, stillCurrent, openConflict, restored: (paths) => oweSyncRef.current(paths) }))) return;
      let reloadBlockedPath: string | null = null;
      if (changedOnDisk.size || result.deletedLocal.length) {
        await refreshProject({ expectedRoot: syncRoot, generation: syncGeneration });
        if (!stillCurrent()) return;
        const currentActiveFile = activeFileRef.current;
        if (currentActiveFile && changedOnDisk.has(currentActiveFile)) {
          const buffer = sourceRef.current;
          const reloaded = await loadFile(currentActiveFile, {
            restoreView: false,
            expectedProjectRoot: syncRoot,
            projectGeneration: syncGeneration,
            canCommit: () => activeFileRef.current === currentActiveFile
              && sourceRef.current === buffer && sourceRef.current === savedSourceRef.current,
          });
          if (!reloaded) reloadBlockedPath = currentActiveFile;
          if (!stillCurrent()) return;
        }
      }
      const incoming = result.pulled.length > 0 || result.merged.length > 0
        || result.conflicts.length > 0 || result.deletedLocal.length > 0;
      if (incoming || hadUnsavedEdits) {
        await compile();
        if (!stillCurrent()) return;
      }
      const reconciled = new Set([...result.pushed, ...result.pulled, ...result.merged]);
      for (const [path, token] of externalBatch) {
        if (path === reloadBlockedPath || livePaths.includes(path) || externalChangesRef.current.get(path) !== token) continue;
        externalChangesRef.current.delete(path);
        reconciled.add(path);
      }
      for (const path of [
        ...externalChangesRef.current.keys(),
        ...promotingPathsRef.current.keys(),
        ...pausedForTogglePathsRef.current,
        ...(reloadBlockedPath ? [reloadBlockedPath] : []),
        ...unsettledPaths(result),
      ]) reconciled.delete(path);
      if (!result.readOnly) resumeRealtimePathsRef.current([...reconciled]);
      if (!options?.auto || result.pulled.length || result.pushed.length || result.merged.length) {
        trace.ok(overleafSyncSummary(result));
      } else trace.finish("success", overleafSyncSummary(result));
      if (incoming || hadUnsavedEdits || result.pushed.length > 0) {
        void invoke<string | null>("git_auto_commit", {
          message: AUTO_COMMIT_MESSAGES.overleafSync, author: null, projectRoot: syncRoot,
        }).catch(() => {});
      }
      refreshOverleafLink();
    } catch (reason) {
      if (stillCurrent()) {
        const refused = isOverleafProjectRefusal(toMessage(reason));
        if (refused) overleafRefusalsRef.current += 1;
        const retryable = isTransientOverleafTransportFailure(reason)
          || (refused && overleafRefusalsRef.current < OVERLEAF_REFUSAL_RETRIES);
        if (options?.auto && retryable) {
          overleafTransportRetryRef.current = true;
          trace.enrich({ retry_scheduled: true });
          trace.fail(reason, { toast: false });
        } else if (isOverleafSignedOut(reason)) {
          trace.fail(reason, {
            title: t`Overleaf sync paused`,
            detail: t`Your Overleaf session ended. Your edits stay on this Mac until you sign in`,
            primaryAction: { label: t`Sign in to Overleaf`, onClick: () => openOverleafSettingsRef.current() },
          });
        } else if (refused) {
          overleafTransportRetryRef.current = false;
          trace.fail(reason, {
            title: t`Overleaf refused this project`,
            detail: t`You are still signed in. Check that the project still opens on Overleaf; your edits stay on this Mac`,
            primaryAction: { label: t`Sync again`, onClick: () => void overleafSyncRef.current() },
          });
        } else if (isTransientOverleafTransportFailure(reason)) {
          trace.fail(reason, {
            title: t`Couldn’t reach Overleaf`,
            detail: t`Your edits stay on this Mac until the next sync`,
            primaryAction: { label: t`Sync again`, onClick: () => void overleafSyncRef.current() },
          });
        } else {
          trace.fail(reason);
        }
      }
    } finally {
      trace.finish("cancelled", t`Overleaf sync cancelled`);
      release();
    }
  }, [
    activeFileRef, compile, currentOverleafLivePaths, holdSyncGate, loadFile, openOverleafSettingsRef, openProjectFile,
    overleafSyncingRef, project, projectGuard, projectOperationGenerationRef, refreshOverleafLink, refreshProject,
    save, savedSourceRef, settleRemoteDeletes, sourceRef, t, wholeFileEditingPathsRef,
  ]);
  useLayoutEffect(() => {
    overleafSyncRef.current = runOverleafSync;
  }, [runOverleafSync]);

  const flushBoundaryPathsSoon = useCallback(() => {
    restartTimer(wholeFileBoundaryTimerRef, OVERLEAF_WHOLE_FILE_SETTLE_MS, () => {
      const pathsToFlush = Array.from(wholeFileBoundaryPathsRef.current);
      wholeFileBoundaryPathsRef.current.clear();
      void flushDeferredWholeFileSyncRef.current(pathsToFlush);
    });
  }, []);

  const flushDeferredWholeFileSync = useCallback(async (paths?: readonly string[]) => {
    if (!overleafLink || overleafSyncMode !== "live" || !project?.root) return;
    captureSavedPaths();
    const deferred = deferredWholeFilePathsRef.current;
    const requested = paths ?? Array.from(deferred);
    const drafts = new Set(wholeFileDraftPathsRef.current);
    const ready = requested.filter((path) => deferred.has(path) && !drafts.has(path));
    if (!ready.length) {
      if (requested.some((path) => deferred.has(path))) {
        restartTimer(wholeFileIdleTimerRef, OVERLEAF_WHOLE_FILE_IDLE_MS, () => void flushDeferredWholeFileSyncRef.current());
      }
      return;
    }
    const syncRoot = project.root;
    if (overleafSyncingRef.current) await overleafSyncSettledRef.current;
    if (projectRef.current?.root !== syncRoot) return;
    const pathsToSync = ready.filter((path) => deferred.has(path));
    if (!pathsToSync.length) return;
    if (promotingPathsRef.current.size > 0 || togglingTrackChangesRef.current !== null) {
      if (paths) {
        for (const p of pathsToSync) wholeFileBoundaryPathsRef.current.add(p);
        flushBoundaryPathsSoon();
      } else {
        restartTimer(wholeFileIdleTimerRef, OVERLEAF_WHOLE_FILE_SETTLE_MS, () => void flushDeferredWholeFileSyncRef.current());
      }
      return;
    }
    await autoSync({ includeWholeFilePaths: pathsToSync });
  }, [autoSync, captureSavedPaths, flushBoundaryPathsSoon, overleafLink, overleafSyncMode, overleafSyncSettledRef, overleafSyncingRef, project?.root, projectRef, wholeFileDraftPathsRef]);
  useLayoutEffect(() => {
    flushDeferredWholeFileSyncRef.current = flushDeferredWholeFileSync;
  }, [flushDeferredWholeFileSync]);

  const previousWholeFileEditingPathsRef = useRef<readonly string[]>(wholeFileEditingPaths);
  useEffect(() => {
    const editing = new Set(wholeFileEditingPaths);
    const left = previousWholeFileEditingPathsRef.current.filter((path) => !editing.has(path));
    previousWholeFileEditingPathsRef.current = wholeFileEditingPaths;
    for (const path of left) {
      if (savedPathsRef.current.delete(path)) deferredWholeFilePathsRef.current.add(path);
    }
    const pending = left.filter((path) => deferredWholeFilePathsRef.current.has(path));
    if (!pending.length) return;
    for (const path of pending) wholeFileBoundaryPathsRef.current.add(path);
    flushBoundaryPathsSoon();
  }, [flushBoundaryPathsSoon, savedPathsRef, wholeFileEditingPaths]);

  useEffect(() => {
    if (!overleafLink || overleafSyncMode !== "live") return;
    const onBlur = () => restartTimer(wholeFileBoundaryTimerRef, OVERLEAF_WHOLE_FILE_SETTLE_MS, () => void flushDeferredWholeFileSyncRef.current());
    window.addEventListener("blur", onBlur);
    return () => window.removeEventListener("blur", onBlur);
  }, [overleafLink, overleafSyncMode]);

  useEffect(() => {
    const clearProjectSyncState = () => {
      resetHoldsRef.current();
      overleafTransportRetryRef.current = false;
      overleafRefusalsRef.current = 0;
      deferredWholeFilePathsRef.current.clear();
      wholeFileBoundaryPathsRef.current.clear();
      savedPathsRef.current.clear();
      clearTimer(wholeFileIdleTimerRef);
      clearTimer(wholeFileBoundaryTimerRef);
    };
    clearProjectSyncState();
    if (project?.root) hydrateHoldsRef.current(project.root);
    return clearProjectSyncState;
  }, [project?.root, savedPathsRef]);

  useEffect(() => {
    if (!overleafLink || overleafSyncMode !== "live" || !project?.root) return;
    return startOverleafLivePoll({
      projectRoot: project.root, autoSync, channelLive: overleafChannelLiveRef, syncing: overleafSyncingRef,
      transportRetry: overleafTransportRetryRef, externalChanges: externalChangesRef,
      heldPaths: blockedLivePathsRef, refusals: overleafRefusalsRef, lastAutoSync: lastAutoSyncRef,
    });
  }, [autoSync, overleafLink, overleafSyncMode, overleafSyncingRef, project?.root]);

  const overleafRealtime = useOverleafRealtime({
    store: overleafStore,
    enabled: overleafLink !== null,
    documents: overleafSyncMode === "live",
    projectRoot: project?.root ?? null,
    activeFile: isWholeFileEditorPath(activeFile) ? null : activeFile,
    heldPaths: blockedLivePathsRef,
    onRemoteText: (text, context) => applyOverleafRemoteText(deps, text, context),
    onNotice: (message) => showNotice(message),
    onNeedsSync: (paths) => oweSyncRef.current(paths),
    onLeaveLive: removeOverleafSyncedPaths,
  });
  useLayoutEffect(() => {
    suspendRealtimePathsRef.current = overleafRealtime.suspendPaths;
    pauseRealtimePathsRef.current = overleafRealtime.pausePaths;
    invalidateParkedProofsRef.current = overleafRealtime.invalidateParkedProofs;
    hasInFlightRealtimeOpRef.current = overleafRealtime.hasInFlightOp;
    overleafEntitiesRef.current = overleafRealtime.entities;
    overleafChannelLiveRef.current = overleafRealtime.status === "live" && overleafSyncMode === "live";
    overleafLivePathsRef.current = overleafRealtime.livePaths;
  });

  const schedulePush = useCallback((gate: () => "go" | "wait" | "drop" = () => "go") => {
    let timer = 0;
    const attempt = () => {
      const verdict = gate();
      if (verdict === "drop") return;
      const wait = verdict === "wait" ? 1_000 : minimumSyncGap(overleafChannelLiveRef.current) - (Date.now() - lastAutoSyncRef.current);
      if (wait > 0) timer = window.setTimeout(attempt, wait);
      else void autoSync();
    };
    timer = window.setTimeout(attempt, OVERLEAF_PUSH_DEBOUNCE_MS);
    return () => window.clearTimeout(timer);
  }, [autoSync]);

  useEffect(() => {
    const projectRoot = project?.root;
    if (!projectRoot) return;
    if (!overleafLink || overleafSyncMode !== "live") {
      if (overleafStartupCheckedRoot.current === projectRoot) overleafStartupCheckedRoot.current = null;
      return;
    }
    if (!["live", "error"].includes(overleafRealtime.status) || overleafStartupCheckedRoot.current === projectRoot) return;
    overleafStartupCheckedRoot.current = projectRoot;
    let cancelled = false;
    const linkGeneration = overleafLinkLoadGenerationRef.current;
    const stillCurrent = () => !cancelled && projectRef.current?.root === projectRoot && overleafLinkLoadGenerationRef.current === linkGeneration;
    void invoke<OverleafProbe>("overleaf_probe", { projectRoot, checkLocal: true, live: currentOverleafLivePaths() }).then((probe) => {
      if (!stillCurrent() || (probe.versionKnown && !probe.changed && !probe.localChanged)) return;
      if (promotingPathsRef.current.size > 0 || togglingTrackChangesRef.current !== null) {
        overleafTransportRetryRef.current = true;
        return;
      }
      void autoSync({ observedRemoteVersion: probe.remoteVersion });
    }).catch(() => {
      if (!stillCurrent()) return;
      if (promotingPathsRef.current.size > 0 || togglingTrackChangesRef.current !== null) {
        overleafTransportRetryRef.current = true;
        return;
      }
      void autoSync();
    });
    return () => { cancelled = true; };
  }, [autoSync, currentOverleafLivePaths, overleafLink, overleafRealtime.status, overleafSyncMode, project?.root, projectRef]);

  useEffect(() => {
    if (overleafLink === null || !project?.root) {
      forgetChannel();
      return;
    }
    const projectRoot = project.root;
    return onOverleafEvent(() => projectRoot, noteChannelEvent);
  }, [forgetChannel, noteChannelEvent, overleafLink, project?.root]);

  const overleafPresence = useOverleafPresence({
    projectRoot: overleafLink ? project?.root ?? null : null,
    docId: overleafRealtime.docId,
    selfId: overleafSelfId,
    readCaret: () => {
      const position = editorPositionRef.current;
      return position?.path === activeFileRef.current ? { row: position.line - 1, column: position.column } : { row: 0, column: 0 };
    },
  });
  useEffect(() => {
    if (editorPosition?.path === activeFile) overleafPresence.publish(editorPosition.line - 1, editorPosition.column);
  }, [editorPosition, activeFile, overleafPresence]);

  const jumpToOverleafPeer = useCallback((peer: PresenceUser) => {
    const path = peer.docId ? overleafDocPaths.get(peer.docId) : null;
    if (path) void openProjectFile(path, { line: (peer.row ?? 0) + 1 });
    else if (peer.name) {
      const name = peer.name;
      showNotice(t`${name} is not in a file right now.`);
    } else showNotice(t`This collaborator is not in a file right now.`);
  }, [overleafDocPaths, openProjectFile, t]);

  const overleafActiveCursors = useMemo<PresenceCursor[]>(() => {
    const docId = overleafRealtime.docId;
    if (!docId || activePaper || activeAsset || overleafDocPaths.get(docId) !== activeFile) return [];
    if (overleafPresence.reconnecting) return [];
    return overleafPresence.peers
      .filter((peer): peer is PresenceUser & { row: number; column: number } => peer.docId === docId && peer.row !== null && peer.column !== null)
      .map(({ name, hue, row, column }) => ({ name: name || t`Anonymous`, hue, row, column }));
  }, [activeAsset, activeFile, activePaper, overleafDocPaths, overleafPresence.peers, overleafPresence.reconnecting, overleafRealtime.docId, t]);

  const overleafChannel = { enabled: overleafLink !== null, projectRoot: project?.root ?? null };
  const overleafChat = useOverleafChat(overleafChannel);
  const overleafAnchors = useMemo(() => new Map(overleafRealtime.comments.map((range) => [range.threadId, range])), [overleafRealtime.comments]);
  const overleafComments = useOverleafComments({ ...overleafChannel, anchor: overleafRealtime.anchorComment });
  const overleafTrackChanges = useOverleafTrackChanges({
    ...overleafChannel,
    docId: overleafRealtime.docId,
    reserveOperation: overleafRealtime.reserveOperation,
    noteReservedOperationUnknown: overleafRealtime.noteReservedOperationUnknown,
    settledVersion: overleafRealtime.settledVersion,
    changes: overleafRealtime.changes,
    canAct: overleafRealtime.canWrite,
    reload: overleafRealtime.reload,
  });

  const trackChangesAvailability = useOverleafTrackChangesAvailability({
    projectRoot: project?.root ?? null,
    status: meta.status,
    statusError: meta.statusError,
    link: currentOverleafLink?.link ?? null,
    mode: overleafSyncMode,
    channel: overleafRealtime.status,
    channelDetail: overleafRealtime.detail,
    permission: overleafRealtime.permission,
    capability: overleafRealtime.capability,
    remoteOn: overleafRealtime.remoteTrackChanges,
    linkSettled: project?.root != null && meta.linkSettledRoot === project.root,
    onLinkUpdated: refreshOverleafLink,
    onReconnectChannel: overleafRealtime.reconnect,
  });
  const overleafAvailable = trackChangesAvailability.availability.kind === "available";
  const overleafReviewActive = trackChangesAvailability.syncEnabled && overleafAvailable;
  const realtimeLocalOptIn = trackChangesAvailability.syncEnabled
    && overleafRealtime.permission !== "readOnly"
    && overleafRealtime.permission !== "review"
    && overleafRealtime.capability !== "unsupported"
    && currentOverleafLink?.link.trackChangesCapability !== "unsupported";
  const reviewState = useSyncExternalStore(reviewMode.subscribe, reviewMode.get);

  const holds = useOverleafReviewHolds({
    project, projectRef, projectOperationGenerationRef, activeFile, activeFileRef, source, sourceRef, savedSourceRef,
    saveGeneration, mountedRef, overleafSyncingRef, overleafSyncSettledRef, openOverleafSettingsRef,
    overleafLinkLoadedRootRef, blockedLivePathsRef, externalChangesRef, promotingPathsRef, pausedForTogglePathsRef,
    enablingTrackChangesRef, togglingTrackChangesRef, pendingPreLinkPathsRef, prevLinkKeyRef, resumeRealtimePathsRef,
    currentOverleafLink, overleafProjectLinked, overleafDocPaths,
    realtimeDocId: overleafRealtime.docId,
    realtimeDocSynced: overleafRealtime.docSynced,
    realtimeChanges: overleafRealtime.changes,
    realtimeCanWrite: overleafRealtime.canWrite,
    rawResumeRealtimePaths: overleafRealtime.resumePaths,
    suspendRealtimePathsRef, pauseRealtimePathsRef, invalidateParkedProofsRef, hasInFlightRealtimeOpRef,
    flushRealtimeTyping: overleafRealtime.flushTyping,
    setRealtimeLocalOptIn: overleafRealtime.setLocalOptIn,
    realtimeLocalOptIn, reviewState,
    syncEnabled: trackChangesAvailability.syncEnabled,
    autoMoveAgent: trackChangesAvailability.autoMoveAgent,
    overleafAvailable, overleafReviewActive,
    checking: trackChangesAvailability.checking,
    reason: trackChangesAvailability.reason,
    checkedAt: trackChangesAvailability.checkedAt,
    setSyncEnabled: trackChangesAvailability.setSyncEnabled,
    refreshAvailability: trackChangesAvailability.refresh,
    acceptRemoteChanges: overleafTrackChanges.accept,
    rejectRemoteChanges: overleafTrackChanges.reject,
    accept, projectGuard, refreshOverleafLink,
  });
  useLayoutEffect(() => {
    oweSyncRef.current = holds.oweSync;
    holdPendingPreLinkRef.current = holds.holdPendingPreLink;
    resetHoldsRef.current = holds.resetHoldsForProject;
    hydrateHoldsRef.current = holds.hydrateHoldsForProject;
  });

  const overleafLinked = overleafLink !== null;
  useEffect(() => {
    if (!overleafLinked || overleafSyncMode !== "live" || !externalChangesRef.current.size) return;
    return schedulePush(() => {
      if (promotingPathsRef.current.size > 0 || togglingTrackChangesRef.current !== null) return "wait";
      const unheld = [...externalChangesRef.current.keys()].filter((path) => !blockedLivePathsRef.current.has(path));
      if (!unheld.length) return "drop";
      return overleafSyncingRef.current || unheld.some((path) => overleafLivePathsRef.current.includes(path)) ? "wait" : "go";
    });
  }, [holds.externalChangeGeneration, overleafLinked, overleafSyncMode, overleafSyncingRef, project?.root, schedulePush]);

  const overleafPeopleHuesKey = peopleHuesKey(collabPeopleHues(overleafPresence.peers, overleafRealtime.changes, overleafTrackChanges.authorName));
  const overleafEditorComments = useMemo(() => projectOverleafEditorComments(
    overleafComments.threads, overleafComments.anchors, overleafDocPaths, overleafRealtime.docId, overleafAnchors,
    peopleHuesFromKey(overleafPeopleHuesKey),
  ), [overleafComments.threads, overleafComments.anchors, overleafDocPaths, overleafRealtime.docId, overleafAnchors, overleafPeopleHuesKey]);
  const overleafCommentsRef = useLatestRef(overleafComments);

  const { messages: overleafChatMessages, markRead: markOverleafChatRead } = overleafChat;
  useEffect(() => {
    if (overleafCollabOpen && overleafCollabTab === "chat") markOverleafChatRead();
  }, [overleafCollabOpen, overleafCollabTab, overleafChatMessages, markOverleafChatRead]);

  const { liveFile: overleafLiveFile, pushLocal: overleafPushLocal } = overleafRealtime;
  useEffect(() => {
    if (
      overleafLiveFile && !holds.togglingTrackChanges && !enablingTrackChangesRef.current
      && (!activeFile || (!blockedLivePathsRef.current.has(activeFile) && !promotingPathsRef.current.has(activeFile)))
    ) {
      overleafPushLocal(source);
    }
  }, [activeFile, holds.togglingTrackChanges, overleafLiveFile, overleafPushLocal, source]);

  const overleafRealtimeNotified = useRef<string | null>(null);
  useEffect(() => {
    const detail = overleafRealtime.detail;
    if (overleafRealtime.status !== "error" || !detail || overleafRealtimeNotified.current === detail) return;
    overleafRealtimeNotified.current = detail;
    showNotice(t`Live editing with Overleaf could not start (${detail}). Your project still syncs every few seconds.`);
  }, [overleafRealtime.detail, overleafRealtime.status, t]);

  useEffect(() => {
    if (!overleafLinked || overleafSyncMode !== "live" || saveGeneration === 0) return;
    const savedPaths = captureSavedPaths();
    const wholeFilePaths = savedPaths.filter(isWholeFileEditorPath);
    if (wholeFilePaths.length) {
      const editing = new Set(wholeFileEditingPathsRef.current);
      for (const path of wholeFilePaths) {
        if (!editing.has(path)) wholeFileBoundaryPathsRef.current.add(path);
      }
      if (wholeFileBoundaryPathsRef.current.size) flushBoundaryPathsSoon();
      restartTimer(wholeFileIdleTimerRef, OVERLEAF_WHOLE_FILE_IDLE_MS, () => void flushDeferredWholeFileSyncRef.current());
    }
    if (!savedPaths.some((path) => !isWholeFileEditorPath(path))) return;
    return schedulePush(() => (
      overleafSyncingRef.current || promotingPathsRef.current.size > 0 || togglingTrackChangesRef.current !== null ? "wait" : "go"
    ));
  }, [captureSavedPaths, flushBoundaryPathsSoon, overleafLinked, overleafSyncMode, overleafSyncingRef, saveGeneration, savedPathsRef, schedulePush, wholeFileEditingPathsRef]);

  useEffect(() => {
    if (!overleafLink || overleafSyncMode !== "manual" || !project?.root) {
      setOverleafRemoteChanges(false);
      return;
    }
    const projectRoot = project.root;
    let stopped = false;
    const check = () => invoke<OverleafProbe>("overleaf_probe", { projectRoot }).then((probe) => {
      if (!stopped) setOverleafRemoteChanges(probe.changed);
    }, () => undefined);
    void check();
    const stopPolling = visibleInterval(() => void check(), 30_000, { catchUp: false });
    window.addEventListener("focus", check);
    return () => {
      stopped = true;
      stopPolling();
      window.removeEventListener("focus", check);
    };
  }, [overleafLink, overleafSyncMode, project?.root, setOverleafRemoteChanges]);

  useBuildAutoversion(build, overleafLink);

  return {
    overleafLink, overleafProjectLinked, overleafSyncing, overleafSyncMode,
    blockedLivePathsCount: holds.blockedLivePathsCount,
    togglingTrackChanges: holds.togglingTrackChanges,
    overleafRemoteChanges, setOverleafRemoteChanges,
    overleafPickerOpen, setOverleafPickerOpen,
    overleafReviewOpen, setOverleafReviewOpen,
    overleafCollabOpen, setOverleafCollabOpen,
    overleafCollabTab, setOverleafCollabTab,
    conflictPath, setConflictPath,
    overleafSyncRef, overleafSyncingRef,
    refreshOverleafLink,
    toggleOverleafTrackChanges: holds.toggleOverleafTrackChanges,
    publishProjectToOverleaf, runOverleafSync, flushDeferredWholeFileSync, settleRemoteDeletes,
    openCurrentOverleafProject, jumpToOverleafPeer,
    overleafRealtime, overleafPresence, overleafChat, overleafComments,
    overleafCommentsRef,
    overleafTrackChanges, overleafDocPaths, overleafEditorComments, overleafActiveCursors,
    overleafSyncOwed: holds.overleafSyncOwed,
    noteExternalEdits: holds.noteExternalEdits,
  };
}

const keepStore = (store: OverleafConnectionStore) => store;
