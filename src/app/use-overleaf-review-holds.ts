import type { EditorView } from "@codemirror/view";
import { useCallback, useEffect, useLayoutEffect, useMemo, useReducer, useRef, type RefObject } from "react";
import { useLingui } from "@lingui/react/macro";
import type { OverleafLink, ProjectSnapshot } from "../app-types";
import { toMessage } from "../app-utils";
import { setReviewBarOverleafControls } from "../history/review-mode-bar-controls";
import { reviewHunks, type ReviewHunk } from "../history/review-mode-diff";
import { removeOverleafSyncedPaths, setLocalMoveToOverleafHook, setOverleafSyncedPaths } from "../history/review-mode-extension";
import { isReviewablePath, reviewMode, type ReviewModeState } from "../history/review-mode-store";
import type { TrackedChange } from "../overleaf/overleaf-realtime-model";
import { showError, showWarning } from "./notify";
import { toggleOverleafTrackChangesAction } from "./overleaf-review-actions";
import {
  checkReleaseActiveHeldPath, checkReleaseNonActiveHeldPaths,
  holdBaseStorageKey, heldAgentStorageKey, normalizeLf, readHeldAgentPaths, readHoldBaseFingerprints,
  readUnpromotedPaths, sha256Hex, UNKNOWN_HOLD_BASE, unpromotedStorageKey,
} from "./overleaf-review-helpers";
import { moveAllAgentEditsToOverleaf, promoteLocalHunksToOverleaf, type PromoteHunksContext } from "./overleaf-review-promotion";
import type { AcceptExpectation } from "./use-document-store";

type BlockedState = { root: string | null; count: number };
type HoldsState = { toggling: boolean; blocked: BlockedState };
type HoldsAction =
  | { type: "toggling"; value: boolean }
  | { type: "blocked"; root: string | null; count: number }
  | { type: "reset"; root: string | null };

function holdsReducer(state: HoldsState, action: HoldsAction): HoldsState {
  switch (action.type) {
    case "toggling":
      return state.toggling === action.value ? state : { ...state, toggling: action.value };
    case "blocked":
      return state.blocked.root === action.root && state.blocked.count === action.count
        ? state
        : { ...state, blocked: { root: action.root, count: action.count } };
    case "reset":
      return !state.toggling && state.blocked.root === action.root && state.blocked.count === 0
        ? state
        : { toggling: false, blocked: { root: action.root, count: 0 } };
  }
}

const increment = (count: number) => count + 1;

export type OverleafReviewHoldsDeps = {
  project: ProjectSnapshot | null;
  projectRef: RefObject<ProjectSnapshot | null>;
  projectOperationGenerationRef: RefObject<number>;
  activeFile: string;
  activeFileRef: RefObject<string>;
  source: string;
  sourceRef: RefObject<string>;
  savedSourceRef: RefObject<string>;
  saveGeneration: number;
  mountedRef: RefObject<boolean>;
  overleafSyncingRef: RefObject<boolean>;
  overleafSyncSettledRef: RefObject<Promise<void> | null>;
  openOverleafSettingsRef: RefObject<() => void>;
  overleafLinkLoadedRootRef: RefObject<string | null>;
  blockedLivePathsRef: RefObject<Set<string>>;
  externalChangesRef: RefObject<Map<string, symbol>>;
  promotingPathsRef: RefObject<Map<string, symbol>>;
  pausedForTogglePathsRef: RefObject<Set<string>>;
  enablingTrackChangesRef: RefObject<boolean>;
  togglingTrackChangesRef: RefObject<symbol | null>;
  pendingPreLinkPathsRef: RefObject<Set<string>>;
  prevLinkKeyRef: RefObject<string | null>;
  resumeRealtimePathsRef: RefObject<(paths: readonly string[], options?: { forceFullJoin?: boolean }) => void>;
  currentOverleafLink: { root: string; link: OverleafLink; active: boolean } | null;
  overleafProjectLinked: boolean;
  overleafDocPaths: Map<string, string>;
  realtimeDocId: string | null;
  realtimeDocSynced: boolean;
  realtimeChanges: TrackedChange[];
  realtimeCanWrite: boolean;
  rawResumeRealtimePaths: (paths: readonly string[], options?: { forceFullJoin?: boolean }) => void;
  suspendRealtimePathsRef: RefObject<(paths: readonly string[]) => void>;
  pauseRealtimePathsRef: RefObject<(paths: readonly string[]) => Promise<boolean>>;
  invalidateParkedProofsRef: RefObject<(paths: readonly string[]) => void>;
  hasInFlightRealtimeOpRef: RefObject<(path: string) => boolean>;
  flushRealtimeTyping: () => void;
  setRealtimeLocalOptIn: (value: boolean) => void;
  realtimeLocalOptIn: boolean;
  reviewState: ReviewModeState;
  syncEnabled: boolean;
  autoMoveAgent: boolean;
  overleafAvailable: boolean;
  overleafReviewActive: boolean;
  checking: boolean;
  reason: string | null;
  checkedAt: string | null;
  setSyncEnabled: (enabled: boolean) => Promise<void>;
  refreshAvailability: () => Promise<void> | void;
  acceptRemoteChanges: (ids: string[]) => Promise<unknown>;
  rejectRemoteChanges: (items: TrackedChange[]) => Promise<unknown>;
  accept: (path: string, content: string, expect: "clean" | AcceptExpectation) => boolean;
  projectGuard: (root: string, generation: number) => () => boolean;
  refreshOverleafLink: () => void;
};

export function useOverleafReviewHolds(deps: OverleafReviewHoldsDeps) {
  const {
    project, projectRef, projectOperationGenerationRef, activeFile, activeFileRef, source, sourceRef, savedSourceRef,
    saveGeneration, mountedRef, overleafSyncingRef, overleafSyncSettledRef, openOverleafSettingsRef,
    overleafLinkLoadedRootRef, blockedLivePathsRef, externalChangesRef, promotingPathsRef, pausedForTogglePathsRef,
    enablingTrackChangesRef, togglingTrackChangesRef, pendingPreLinkPathsRef, prevLinkKeyRef, resumeRealtimePathsRef,
    currentOverleafLink, overleafProjectLinked, overleafDocPaths,
    realtimeDocId, realtimeDocSynced, realtimeChanges, realtimeCanWrite, rawResumeRealtimePaths,
    suspendRealtimePathsRef, pauseRealtimePathsRef, invalidateParkedProofsRef, hasInFlightRealtimeOpRef,
    flushRealtimeTyping, setRealtimeLocalOptIn, realtimeLocalOptIn, reviewState, syncEnabled, autoMoveAgent,
    overleafAvailable, overleafReviewActive, checking, reason, checkedAt, setSyncEnabled, refreshAvailability,
    acceptRemoteChanges, rejectRemoteChanges, accept, projectGuard, refreshOverleafLink,
  } = deps;
  const { t } = useLingui();

  const [state, dispatch] = useReducer(holdsReducer, {
    toggling: false,
    blocked: { root: project?.root ?? null, count: 0 },
  });
  const togglingTrackChanges = state.toggling;
  const blockedLivePathsCount = state.blocked.root === (project?.root ?? null) ? state.blocked.count : 0;
  const [focusTick, bumpFocusTick] = useReducer(increment, 0);
  const [syncRestoreTick, bumpSyncRestoreTick] = useReducer(increment, 0);
  const [externalChangeGeneration, bumpExternalChangeGeneration] = useReducer(increment, 0);

  const prevStopConfirmedRef = useRef<{ root: string; rev: number } | null>(null);
  const suppressedStopRevisionRef = useRef<number | null>(null);
  const heldAgentPathsRef = useRef(new Set<string>());
  const unpromotedPathsRef = useRef(new Set<string>());
  const holdBaseFingerprintsRef = useRef(new Map<string, string>());
  const movingAllAgentEditsRef = useRef<symbol | null>(null);
  const projectSessionTokenRef = useRef<symbol>(Symbol());
  const autoStartAttemptedKeyRef = useRef<string | null>(null);
  const syncEnabledRef = useRef(false);
  const overleafAvailableRef = useRef(false);
  const overleafReviewActiveRef = useRef(false);
  const autoMoveAgentRef = useRef(false);

  const setTogglingTrackChanges = useCallback((value: boolean) => {
    dispatch({ type: "toggling", value });
  }, []);

  const syncBlockedPaths = useCallback(() => {
    const next = new Set<string>(heldAgentPathsRef.current);
    for (const p of unpromotedPathsRef.current) next.add(p);
    blockedLivePathsRef.current = next;
    dispatch({ type: "blocked", root: projectRef.current?.root ?? null, count: next.size });
  }, [blockedLivePathsRef, projectRef]);

  const persistHeldAgentPaths = useCallback((root: string | undefined) => {
    syncBlockedPaths();
    for (const path of [...holdBaseFingerprintsRef.current.keys()]) {
      if (!blockedLivePathsRef.current.has(path)) holdBaseFingerprintsRef.current.delete(path);
    }
    if (!root) return;
    try {
      const heldKey = heldAgentStorageKey(root);
      if (heldAgentPathsRef.current.size === 0) localStorage.removeItem(heldKey);
      else localStorage.setItem(heldKey, JSON.stringify([...heldAgentPathsRef.current]));
      const unpromotedKey = unpromotedStorageKey(root);
      if (unpromotedPathsRef.current.size === 0) localStorage.removeItem(unpromotedKey);
      else localStorage.setItem(unpromotedKey, JSON.stringify([...unpromotedPathsRef.current]));
      const holdBaseKey = holdBaseStorageKey(root);
      if (holdBaseFingerprintsRef.current.size === 0) localStorage.removeItem(holdBaseKey);
      else localStorage.setItem(holdBaseKey, JSON.stringify(Object.fromEntries(holdBaseFingerprintsRef.current)));
    } catch {
      // Storage quota/availability failure must not break sync.
    }
  }, [blockedLivePathsRef, syncBlockedPaths]);

  const recordHoldBase = useCallback((path: string, base: string | null) => {
    if (!holdBaseFingerprintsRef.current.has(path)) {
      holdBaseFingerprintsRef.current.set(path, base !== null ? sha256Hex(base) : UNKNOWN_HOLD_BASE);
    }
  }, []);

  const holdBaseMatches = useCallback((path: string, base: string): boolean => {
    const expected = holdBaseFingerprintsRef.current.get(path);
    return expected !== undefined && expected !== UNKNOWN_HOLD_BASE && expected === sha256Hex(base);
  }, []);

  const overleafSyncOwed = useCallback((path: string) => externalChangesRef.current.has(path), [externalChangesRef]);

  const oweSync = useCallback((paths: Iterable<string>) => {
    const reviewablePaths: string[] = [];
    for (const path of paths) {
      if (isReviewablePath(path)) reviewablePaths.push(path);
      externalChangesRef.current.set(path, Symbol());
    }
    if (reviewablePaths.length > 0) removeOverleafSyncedPaths(reviewablePaths);
    bumpExternalChangeGeneration();
  }, [externalChangesRef]);

  const noteExternalEdits = useCallback((paths: readonly string[]) => {
    const root = projectRef.current?.root;
    const preLink = Boolean(root && overleafLinkLoadedRootRef.current !== root);
    const activeForRoot = Boolean(root && reviewMode.get().active && reviewMode.get().root === root);
    let heldChanged = false;
    let heldWhileOff = false;
    for (const path of paths) {
      if (!isReviewablePath(path)) continue;
      if (preLink) {
        pendingPreLinkPathsRef.current.add(path);
      } else if (syncEnabledRef.current && !autoMoveAgentRef.current && !heldAgentPathsRef.current.has(path)) {
        heldAgentPathsRef.current.add(path);
        recordHoldBase(path, activeForRoot ? reviewMode.baseFor(path) : null);
        heldChanged = true;
        if (!activeForRoot) heldWhileOff = true;
      }
    }
    if (heldChanged) persistHeldAgentPaths(root);
    if (heldWhileOff) {
      showWarning(t`An external or Agent edit was held locally because Track changes is off. Turn on Track changes or move held edits before resuming Overleaf sync.`);
    }
    suspendRealtimePathsRef.current(paths);
  }, [overleafLinkLoadedRootRef, pendingPreLinkPathsRef, persistHeldAgentPaths, projectRef, recordHoldBase, suspendRealtimePathsRef, t]);

  const safeResumeRealtimePaths = useCallback((paths: readonly string[], options?: { forceFullJoin?: boolean }) => {
    const allowed = paths.filter((path) => (
      !blockedLivePathsRef.current.has(path)
      && !promotingPathsRef.current.has(path)
      && !pausedForTogglePathsRef.current.has(path)
      && !externalChangesRef.current.has(path)
    ));
    if (allowed.length) rawResumeRealtimePaths(allowed, options);
  }, [blockedLivePathsRef, externalChangesRef, pausedForTogglePathsRef, promotingPathsRef, rawResumeRealtimePaths]);

  useLayoutEffect(() => {
    resumeRealtimePathsRef.current = safeResumeRealtimePaths;
    syncEnabledRef.current = syncEnabled;
    overleafAvailableRef.current = overleafAvailable;
    overleafReviewActiveRef.current = overleafReviewActive;
    autoMoveAgentRef.current = autoMoveAgent;
    setRealtimeLocalOptIn(realtimeLocalOptIn);
  });

  useEffect(() => {
    const onFocus = () => {
      if (blockedLivePathsRef.current.size > 0) bumpFocusTick();
    };
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
  }, [blockedLivePathsRef]);

  const resetHoldsForProject = useCallback(() => {
    projectSessionTokenRef.current = Symbol();
    externalChangesRef.current.clear();
    heldAgentPathsRef.current.clear();
    unpromotedPathsRef.current.clear();
    holdBaseFingerprintsRef.current.clear();
    blockedLivePathsRef.current.clear();
    dispatch({ type: "reset", root: projectRef.current?.root ?? null });
    autoStartAttemptedKeyRef.current = null;
    prevStopConfirmedRef.current = null;
    suppressedStopRevisionRef.current = null;
    promotingPathsRef.current.clear();
    pausedForTogglePathsRef.current.clear();
    movingAllAgentEditsRef.current = null;
    togglingTrackChangesRef.current = null;
    enablingTrackChangesRef.current = false;
  }, [blockedLivePathsRef, enablingTrackChangesRef, externalChangesRef, pausedForTogglePathsRef, projectRef, promotingPathsRef, togglingTrackChangesRef]);

  const hydrateHoldsForProject = useCallback((root: string) => {
    heldAgentPathsRef.current = readHeldAgentPaths(root);
    unpromotedPathsRef.current = readUnpromotedPaths(root);
    holdBaseFingerprintsRef.current = readHoldBaseFingerprints(root);
    syncBlockedPaths();
    if (blockedLivePathsRef.current.size > 0) bumpExternalChangeGeneration();
  }, [blockedLivePathsRef, syncBlockedPaths]);

  const promoteContext = useMemo<PromoteHunksContext>(() => ({
    projectRef,
    projectOperationGenerationRef,
    projectSessionTokenRef,
    activeFileRef,
    sourceRef,
    savedSourceRef,
    overleafSyncingRef,
    overleafSyncSettledRef,
    enablingTrackChangesRef,
    overleafAvailableRef,
    overleafReviewActiveRef,
    promotingPathsRef,
    pausedForTogglePathsRef,
    externalChangesRef,
    heldAgentPathsRef,
    unpromotedPathsRef,
    holdBaseFingerprintsRef,
    blockedLivePathsRef,
    pauseRealtimePathsRef,
    invalidateParkedProofsRef,
    hasInFlightRealtimeOpRef,
    expectedProjectId: currentOverleafLink?.link.projectId ?? null,
    accept,
    projectGuard,
    holdBaseMatches,
    persistHeldAgentPaths,
    safeResumeRealtimePaths,
    refreshOverleafLink,
    bumpExternalChangeGeneration,
  }), [
    accept, activeFileRef, blockedLivePathsRef, currentOverleafLink?.link.projectId, enablingTrackChangesRef,
    externalChangesRef, hasInFlightRealtimeOpRef, holdBaseMatches, invalidateParkedProofsRef,
    overleafSyncSettledRef, overleafSyncingRef, pauseRealtimePathsRef, pausedForTogglePathsRef,
    persistHeldAgentPaths, projectGuard, projectOperationGenerationRef, projectRef, promotingPathsRef,
    refreshOverleafLink, safeResumeRealtimePaths, savedSourceRef, sourceRef,
  ]);

  const toggleOverleafTrackChanges = useCallback((enabled: boolean) => toggleOverleafTrackChangesAction({
    ...promoteContext,
    mountedRef,
    togglingTrackChangesRef,
    suppressedStopRevisionRef,
    autoMoveAgentRef,
    setTogglingTrackChanges,
    setSyncEnabled,
    flushRealtimeTyping,
    bumpSyncRestoreTick,
    recordHoldBase,
  }, enabled), [flushRealtimeTyping, mountedRef, promoteContext, recordHoldBase, setSyncEnabled, setTogglingTrackChanges, togglingTrackChangesRef]);

  useEffect(() => {
    const root = project?.root;
    if (!root || reviewState.root !== root || enablingTrackChangesRef.current) return;
    const prev = prevStopConfirmedRef.current;
    prevStopConfirmedRef.current = { root, rev: reviewState.stopConfirmedRevision };
    if (suppressedStopRevisionRef.current !== null) {
      if (reviewState.stopConfirmedRevision <= suppressedStopRevisionRef.current) {
        suppressedStopRevisionRef.current = null;
        return;
      }
      suppressedStopRevisionRef.current = null;
    }
    if (prev && prev.root === root && reviewState.stopConfirmedRevision > prev.rev && !reviewState.active) {
      const released = [...blockedLivePathsRef.current];
      if (released.length > 0) {
        heldAgentPathsRef.current.clear();
        unpromotedPathsRef.current.clear();
        holdBaseFingerprintsRef.current.clear();
        persistHeldAgentPaths(root);
        safeResumeRealtimePaths(released);
        bumpExternalChangeGeneration();
      }
    }
  }, [blockedLivePathsRef, enablingTrackChangesRef, persistHeldAgentPaths, project?.root, reviewState.active, reviewState.root, reviewState.stopConfirmedRevision, safeResumeRealtimePaths, togglingTrackChanges]);

  useEffect(() => {
    if (currentOverleafLink === null || currentOverleafLink.root !== project?.root || reviewState.root !== project?.root) return;
    const holdActive = syncEnabled && !autoMoveAgent;
    const key = `${project.root}:${currentOverleafLink.link.projectId}:${holdActive ? "hold" : "off"}`;
    if (!holdActive) {
      autoStartAttemptedKeyRef.current = key;
      return;
    }
    if (autoStartAttemptedKeyRef.current === key) return;
    autoStartAttemptedKeyRef.current = key;
    if (!reviewState.active) {
      const path = activeFileRef.current;
      void reviewMode.start(path ? { path, text: normalizeLf(sourceRef.current) } : undefined);
    }
  }, [activeFileRef, autoMoveAgent, currentOverleafLink, project?.root, reviewState.active, reviewState.root, sourceRef, syncEnabled]);

  useEffect(() => {
    const root = project?.root;
    if (!root || enablingTrackChangesRef.current) return;
    if (currentOverleafLink !== null && currentOverleafLink.root === root) {
      prevLinkKeyRef.current = `${root}:${currentOverleafLink.link.projectId}`;
      const released = new Set<string>();
      if (!syncEnabled && unpromotedPathsRef.current.size > 0) {
        for (const p of unpromotedPathsRef.current) released.add(p);
        unpromotedPathsRef.current.clear();
      }
      if ((!syncEnabled || autoMoveAgent) && heldAgentPathsRef.current.size > 0) {
        for (const p of heldAgentPathsRef.current) released.add(p);
        heldAgentPathsRef.current.clear();
      }
      if (released.size > 0) {
        for (const p of released) {
          if (!heldAgentPathsRef.current.has(p) && !unpromotedPathsRef.current.has(p)) {
            holdBaseFingerprintsRef.current.delete(p);
          }
        }
        persistHeldAgentPaths(root);
        safeResumeRealtimePaths([...released]);
        bumpExternalChangeGeneration();
      }
      return;
    }
    if (overleafLinkLoadedRootRef.current === root && prevLinkKeyRef.current?.startsWith(`${root}:`)) {
      prevLinkKeyRef.current = null;
      const released = [...blockedLivePathsRef.current];
      heldAgentPathsRef.current.clear();
      unpromotedPathsRef.current.clear();
      holdBaseFingerprintsRef.current.clear();
      persistHeldAgentPaths(root);
      if (released.length > 0) {
        safeResumeRealtimePaths(released);
        bumpExternalChangeGeneration();
      }
    }
  }, [autoMoveAgent, blockedLivePathsRef, currentOverleafLink, enablingTrackChangesRef, overleafLinkLoadedRootRef, persistHeldAgentPaths, prevLinkKeyRef, project?.root, safeResumeRealtimePaths, syncEnabled]);

  useEffect(() => {
    const root = project?.root;
    if (
      !root || !activeFile || !reviewState.active || reviewState.root !== root
      || !blockedLivePathsRef.current.has(activeFile)
      || promotingPathsRef.current.has(activeFile)
      || pausedForTogglePathsRef.current.has(activeFile)
    ) return;
    const base = reviewMode.baseFor(activeFile);
    if (base === null) {
      heldAgentPathsRef.current.delete(activeFile);
      unpromotedPathsRef.current.delete(activeFile);
      holdBaseFingerprintsRef.current.delete(activeFile);
      persistHeldAgentPaths(root);
      safeResumeRealtimePaths([activeFile]);
      bumpExternalChangeGeneration();
      return;
    }
    if (source !== savedSourceRef.current || reviewHunks(base, normalizeLf(source)).length !== 0 || !holdBaseMatches(activeFile, base)) {
      return;
    }
    let cancelled = false;
    void checkReleaseActiveHeldPath({
      root, stillCurrent: projectGuard(root, projectOperationGenerationRef.current), isCancelled: () => cancelled,
      activeFileRef, sourceRef, savedSourceRef, promotingPathsRef, pausedForTogglePathsRef, externalChangesRef,
      heldAgentPathsRef, unpromotedPathsRef, holdBaseFingerprintsRef, holdBaseMatches, persistHeldAgentPaths,
      safeResumeRealtimePaths, bumpExternalChangeGeneration,
    }, activeFile, base, source, externalChangesRef.current.get(activeFile));
    return () => { cancelled = true; };
  }, [activeFile, activeFileRef, externalChangeGeneration, focusTick, holdBaseMatches, pausedForTogglePathsRef, persistHeldAgentPaths, project?.root, projectGuard, projectOperationGenerationRef, promotingPathsRef, reviewState, safeResumeRealtimePaths, saveGeneration, savedSourceRef, source, sourceRef, externalChangesRef, blockedLivePathsRef]);

  useEffect(() => {
    const root = project?.root;
    if (!root || blockedLivePathsRef.current.size === 0 || !reviewState.active || reviewState.root !== root) return;
    const released: string[] = [];
    const nonActiveToCheck: { path: string; base: string; tokenBefore: symbol | undefined }[] = [];
    for (const path of [...blockedLivePathsRef.current]) {
      if (path === activeFile || promotingPathsRef.current.has(path) || pausedForTogglePathsRef.current.has(path)) continue;
      const base = reviewMode.baseFor(path);
      if (base === null) {
        heldAgentPathsRef.current.delete(path);
        unpromotedPathsRef.current.delete(path);
        holdBaseFingerprintsRef.current.delete(path);
        released.push(path);
      } else {
        nonActiveToCheck.push({ path, base, tokenBefore: externalChangesRef.current.get(path) });
      }
    }
    if (released.length > 0) {
      persistHeldAgentPaths(root);
      safeResumeRealtimePaths(released);
      bumpExternalChangeGeneration();
    }
    if (nonActiveToCheck.length > 0) {
      let cancelled = false;
      void checkReleaseNonActiveHeldPaths({
        root, stillCurrent: projectGuard(root, projectOperationGenerationRef.current), isCancelled: () => cancelled,
        activeFileRef, sourceRef, savedSourceRef, promotingPathsRef, pausedForTogglePathsRef, externalChangesRef,
        heldAgentPathsRef, unpromotedPathsRef, holdBaseFingerprintsRef, holdBaseMatches, persistHeldAgentPaths,
        safeResumeRealtimePaths, bumpExternalChangeGeneration,
      }, nonActiveToCheck);
      return () => { cancelled = true; };
    }
  }, [activeFile, activeFileRef, blockedLivePathsRef, externalChangeGeneration, externalChangesRef, focusTick, holdBaseMatches, pausedForTogglePathsRef, persistHeldAgentPaths, project?.root, projectGuard, projectOperationGenerationRef, promotingPathsRef, reviewState, safeResumeRealtimePaths, saveGeneration, savedSourceRef, sourceRef]);

  const activeLocalBase = useMemo(
    () => (activeFile && reviewState.active && reviewState.root === project?.root ? reviewMode.baseFor(activeFile) : null),
    [activeFile, project?.root, reviewState],
  );
  const activeHasLocalHunks = useMemo(
    () => Boolean(overleafReviewActive && activeLocalBase !== null && reviewHunks(activeLocalBase, normalizeLf(source)).length > 0),
    [activeLocalBase, overleafReviewActive, source],
  );
  useLayoutEffect(() => {
    const activeFileIsLive = Boolean(
      realtimeDocSynced && activeFile && realtimeDocId && overleafDocPaths.get(realtimeDocId) === activeFile,
    );
    if (
      overleafReviewActive && !togglingTrackChanges && activeFileIsLive && activeFile
      && !blockedLivePathsRef.current.has(activeFile) && !activeHasLocalHunks
    ) {
      setOverleafSyncedPaths(new Set([activeFile]));
    } else {
      setOverleafSyncedPaths(new Set());
    }
  }, [activeFile, activeHasLocalHunks, blockedLivePathsRef, externalChangeGeneration, overleafDocPaths, overleafReviewActive, realtimeDocId, realtimeDocSynced, syncRestoreTick, togglingTrackChanges]);
  useEffect(() => () => setOverleafSyncedPaths(new Set()), []);

  const overleafCallbacksRef = useRef<{
    onToggle: (enabled: boolean) => void;
    onRefresh: () => void;
    onOpenSettings: () => void;
    onMoveAllAgentEdits: () => void;
    onMoveHunk: (path: string, hunk: ReviewHunk, base: string, current: string) => void;
    onRemoteStep: (view: EditorView, direction: 1 | -1) => void;
    onRemoteAcceptAll: () => void;
    onRemoteRejectAll: () => void;
  }>({
    onToggle: () => {},
    onRefresh: () => {},
    onOpenSettings: () => {},
    onMoveAllAgentEdits: () => {},
    onMoveHunk: () => {},
    onRemoteStep: () => {},
    onRemoteAcceptAll: () => {},
    onRemoteRejectAll: () => {},
  });
  useLayoutEffect(() => {
    overleafCallbacksRef.current = {
      onToggle: (enabled) => {
        void toggleOverleafTrackChanges(enabled).catch((err) => {
          showError(t`Overleaf Review sync unavailable: ${toMessage(err)}`);
        });
      },
      onRefresh: () => void refreshAvailability(),
      onOpenSettings: () => openOverleafSettingsRef.current(),
      onMoveAllAgentEdits: () => {
        void moveAllAgentEditsToOverleaf({
          ...promoteContext,
          movingAllAgentEditsRef,
          togglingTrackChangesRef,
        });
      },
      onMoveHunk: (path, hunk, base, current) => {
        const root = projectRef.current?.root;
        if (!root || !overleafReviewActiveRef.current || togglingTrackChangesRef.current !== null) return;
        const gen = projectOperationGenerationRef.current;
        void promoteLocalHunksToOverleaf(promoteContext, path, base, current, [hunk], { root, gen });
      },
      onRemoteStep: (view, direction) => {
        if (!realtimeChanges.length) return;
        const { from, to } = view.state.selection.main;
        const sorted = [...realtimeChanges].sort((a, b) => a.position - b.position);
        const target = direction > 0
          ? sorted.find((c) => c.position > to) ?? sorted[0]!
          : [...sorted].reverse().find((c) => c.position < from) ?? sorted[sorted.length - 1]!;
        const pos = Math.max(0, Math.min(target.position, view.state.doc.length));
        const end = target.deletion ? pos : Math.max(pos, Math.min(pos + target.text.length, view.state.doc.length));
        view.dispatch({ selection: { anchor: pos, head: end }, scrollIntoView: true, userEvent: "select.review" });
        view.focus();
      },
      onRemoteAcceptAll: () => {
        const ids = realtimeChanges.map((c) => c.id);
        if (ids.length) void acceptRemoteChanges(ids).catch((err) => showError(toMessage(err)));
      },
      onRemoteRejectAll: () => {
        if (realtimeChanges.length) void rejectRemoteChanges(realtimeChanges).catch((err) => showError(toMessage(err)));
      },
    };
  });

  useEffect(() => {
    setReviewBarOverleafControls({
      linked: overleafProjectLinked,
      enabled: syncEnabled,
      available: overleafAvailable,
      active: overleafReviewActive,
      checking,
      toggling: togglingTrackChanges,
      blockedCount: blockedLivePathsCount,
      reason,
      lastChecked: checkedAt,
      autoMoveAgentEdits: autoMoveAgent,
      remoteCount: realtimeChanges.length,
      canAcceptRemote: realtimeCanWrite,
      onRemoteStep: (view, direction) => overleafCallbacksRef.current.onRemoteStep(view, direction),
      onRemoteAcceptAll: () => overleafCallbacksRef.current.onRemoteAcceptAll(),
      onRemoteRejectAll: () => overleafCallbacksRef.current.onRemoteRejectAll(),
      onToggle: (enabled) => overleafCallbacksRef.current.onToggle(enabled),
      onRefresh: () => overleafCallbacksRef.current.onRefresh(),
      onOpenSettings: () => overleafCallbacksRef.current.onOpenSettings(),
      onMoveAllAgentEdits: () => overleafCallbacksRef.current.onMoveAllAgentEdits(),
    });
    setLocalMoveToOverleafHook({
      enabled: syncEnabled,
      available: overleafAvailable,
      autoMoveAgentEdits: autoMoveAgent,
      toggling: togglingTrackChanges,
      blockedPaths: new Set(blockedLivePathsRef.current),
      onMoveHunk: (path, hunk, base, current) => overleafCallbacksRef.current.onMoveHunk(path, hunk, base, current),
    });
  }, [
    autoMoveAgent, blockedLivePathsCount, blockedLivePathsRef, checkedAt, checking, externalChangeGeneration,
    overleafAvailable, overleafProjectLinked, overleafReviewActive, project?.root, realtimeCanWrite,
    realtimeChanges.length, reason, syncEnabled, togglingTrackChanges,
  ]);
  useEffect(() => () => {
    setReviewBarOverleafControls(null);
    setLocalMoveToOverleafHook(null);
  }, []);

  const holdPendingPreLink = useCallback((root: string, pending: readonly string[]) => {
    const activeForRoot = reviewMode.get().active && reviewMode.get().root === root;
    const newlyHeld: string[] = [];
    for (const path of pending) {
      if (!heldAgentPathsRef.current.has(path)) {
        heldAgentPathsRef.current.add(path);
        recordHoldBase(path, activeForRoot ? reviewMode.baseFor(path) : null);
        newlyHeld.push(path);
      }
    }
    if (newlyHeld.length > 0) {
      persistHeldAgentPaths(root);
      removeOverleafSyncedPaths(newlyHeld);
      void pauseRealtimePathsRef.current(newlyHeld);
      bumpExternalChangeGeneration();
      if (!activeForRoot) {
        showWarning(t`An external or Agent edit was held locally because Track changes is off. Turn on Track changes or move held edits before resuming Overleaf sync.`);
      }
    }
  }, [pauseRealtimePathsRef, persistHeldAgentPaths, recordHoldBase, t]);

  return {
    togglingTrackChanges,
    blockedLivePathsCount,
    externalChangeGeneration,
    persistHeldAgentPaths,
    recordHoldBase,
    holdPendingPreLink,
    bumpExternalChangeGeneration,
    overleafSyncOwed,
    oweSync,
    noteExternalEdits,
    resetHoldsForProject,
    hydrateHoldsForProject,
    toggleOverleafTrackChanges,
  };
}
