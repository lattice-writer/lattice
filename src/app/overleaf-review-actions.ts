import { t } from "@lingui/core/macro";
import { invoke } from "@tauri-apps/api/core";
import type { RefObject } from "react";
import { chooseAction, toMessage } from "../app-utils";
import { reviewHunks, type ReviewHunk } from "../history/review-mode-diff";
import { removeOverleafSyncedPaths, setOverleafSyncedPaths } from "../history/review-mode-extension";
import { reviewMode } from "../history/review-mode-store";
import { showError, showNotice } from "./notify";
import {
  heldAgentStorageKey, holdBaseStorageKey, normalizeLf,
  readHeldAgentPaths, readHoldBaseFingerprints, readUnpromotedPaths, unpromotedStorageKey,
} from "./overleaf-review-helpers";
import { promoteLocalHunksToOverleaf, type PromoteHunksContext } from "./overleaf-review-promotion";

export type ToggleTrackChangesContext = PromoteHunksContext & {
  mountedRef: RefObject<boolean>;
  togglingTrackChangesRef: RefObject<symbol | null>;
  suppressedStopRevisionRef: RefObject<number | null>;
  autoMoveAgentRef: RefObject<boolean>;
  setTogglingTrackChanges: (value: boolean) => void;
  setSyncEnabled: (enabled: boolean) => Promise<void>;
  flushRealtimeTyping: () => void;
  bumpSyncRestoreTick: () => void;
  recordHoldBase: (path: string, base: string | null) => void;
};

export async function toggleOverleafTrackChangesAction(
  ctx: ToggleTrackChangesContext,
  enabled: boolean,
): Promise<void> {
  if (ctx.togglingTrackChangesRef.current !== null) return;
  const toggleToken = Symbol();
  if (!enabled) {
    if (ctx.promotingPathsRef.current.size > 0) {
      showNotice(t`Waiting for Track changes edits to finish moving to Overleaf.`);
      return;
    }
    ctx.togglingTrackChangesRef.current = toggleToken;
    ctx.setTogglingTrackChanges(true);
    try {
      ctx.flushRealtimeTyping();
      setOverleafSyncedPaths(new Set());
      await ctx.setSyncEnabled(false);
    } catch (reason) {
      ctx.bumpSyncRestoreTick();
      throw reason;
    } finally {
      if (ctx.togglingTrackChangesRef.current === toggleToken) {
        ctx.togglingTrackChangesRef.current = null;
        if (ctx.mountedRef.current) ctx.setTogglingTrackChanges(false);
      }
    }
    return;
  }
  const root = ctx.projectRef.current?.root;
  const gen = ctx.projectOperationGenerationRef.current;
  if (!root) return;
  const stillCurrent = ctx.projectGuard(root, gen);
  const sessionToken = ctx.projectSessionTokenRef.current;
  const autoMoveAtStart = ctx.autoMoveAgentRef.current;
  ctx.togglingTrackChangesRef.current = toggleToken;
  ctx.enablingTrackChangesRef.current = true;
  ctx.setTogglingTrackChanges(true);
  let startedReviewModeHere = false;
  let addedUnpromoted: string[] = [];
  let addedHeld: string[] = [];
  const addedHoldBaseKeys: string[] = [];
  const pausedForToggle: string[] = [];
  let anyPromoted = false;
  const rollbackStarted = async () => {
    if (startedReviewModeHere && stillCurrent()) {
      const revBefore = reviewMode.get().stopConfirmedRevision;
      await reviewMode.stop();
      const revAfter = reviewMode.get().stopConfirmedRevision;
      if (ctx.projectSessionTokenRef.current === sessionToken && revAfter > revBefore) {
        ctx.suppressedStopRevisionRef.current = revAfter;
      }
    }
  };
  const restoreStoredHoldsForRoot = () => {
    if (addedUnpromoted.length === 0 && addedHeld.length === 0 && addedHoldBaseKeys.length === 0) return;
    try {
      const heldKey = heldAgentStorageKey(root);
      const currentHeld = readHeldAgentPaths(root);
      for (const p of addedHeld) currentHeld.delete(p);
      if (currentHeld.size === 0) localStorage.removeItem(heldKey);
      else localStorage.setItem(heldKey, JSON.stringify([...currentHeld]));
      const unpromotedKey = unpromotedStorageKey(root);
      const currentUnpromoted = readUnpromotedPaths(root);
      for (const p of addedUnpromoted) currentUnpromoted.delete(p);
      if (currentUnpromoted.size === 0) localStorage.removeItem(unpromotedKey);
      else localStorage.setItem(unpromotedKey, JSON.stringify([...currentUnpromoted]));
      const holdBaseKey = holdBaseStorageKey(root);
      const currentHoldBases = readHoldBaseFingerprints(root);
      for (const p of addedHoldBaseKeys) currentHoldBases.delete(p);
      if (currentHoldBases.size === 0) localStorage.removeItem(holdBaseKey);
      else localStorage.setItem(holdBaseKey, JSON.stringify(Object.fromEntries(currentHoldBases)));
    } catch {
      // Storage quota/availability failure must not break sync.
    }
    addedUnpromoted = [];
    addedHeld = [];
    addedHoldBaseKeys.length = 0;
  };
  const rollbackHolds = () => {
    if (addedUnpromoted.length === 0 && addedHeld.length === 0 && addedHoldBaseKeys.length === 0) return;
    for (const p of addedUnpromoted) ctx.unpromotedPathsRef.current.delete(p);
    for (const p of addedHeld) ctx.heldAgentPathsRef.current.delete(p);
    for (const p of addedHoldBaseKeys) ctx.holdBaseFingerprintsRef.current.delete(p);
    const added = [...new Set([...addedUnpromoted, ...addedHeld])];
    ctx.persistHeldAgentPaths(root);
    if (ctx.projectRef.current?.root === root) {
      ctx.safeResumeRealtimePaths(added);
    }
    ctx.bumpExternalChangeGeneration();
    addedUnpromoted = [];
    addedHeld = [];
    addedHoldBaseKeys.length = 0;
  };
  const rollbackHoldsForAbort = () => {
    if (ctx.projectSessionTokenRef.current === sessionToken) rollbackHolds();
    else if (ctx.projectRef.current?.root !== root) restoreStoredHoldsForRoot();
  };
  try {
    if (ctx.overleafSyncingRef.current && ctx.overleafSyncSettledRef.current) {
      await ctx.overleafSyncSettledRef.current;
      if (!stillCurrent()) return;
    }
    if (!autoMoveAtStart && !reviewMode.get().active) {
      if (reviewMode.get().root !== root) {
        await reviewMode.load(root);
        if (!stillCurrent()) return;
      }
      if (!reviewMode.get().active && reviewMode.get().root === root) {
        const path = ctx.activeFileRef.current;
        await reviewMode.start(path ? { path, text: normalizeLf(ctx.sourceRef.current) } : undefined);
        startedReviewModeHere = reviewMode.get().active && reviewMode.get().root === root;
        if (!stillCurrent()) return;
        if (!reviewMode.get().active || reviewMode.get().root !== root) {
          return;
        }
      }
    }
    const candidatePaths = new Set<string>([
      ...reviewMode.trackedPaths(),
      ...ctx.heldAgentPathsRef.current,
      ...ctx.unpromotedPathsRef.current,
    ]);
    if (ctx.activeFileRef.current) candidatePaths.add(ctx.activeFileRef.current);
    const pendingFiles: { path: string; base: string; current: string; hunks: ReviewHunk[] }[] = [];
    for (const path of candidatePaths) {
      if (!stillCurrent()) return;
      const base = reviewMode.baseFor(path);
      if (base === null) continue;
      let current: string | null = null;
      if (path === ctx.activeFileRef.current) {
        current = normalizeLf(ctx.sourceRef.current);
      } else {
        try {
          current = normalizeLf(await invoke<string>("read_project_file", { path, projectRoot: root }));
        } catch (err) {
          if (!stillCurrent()) return;
          const stat = await invoke<{ exists?: boolean }>("stat_project_file", { path }).catch(() => null);
          if (!stillCurrent()) return;
          if (stat?.exists === false) continue;
          showError(t`Could not read “${path}”: ${toMessage(err)}`);
          await rollbackStarted();
          return;
        }
      }
      if (!stillCurrent() || current === null) return;
      const hunks = reviewHunks(base, current);
      if (hunks.length > 0) pendingFiles.push({ path, base, current, hunks });
    }
    const totalHunks = pendingFiles.reduce((sum, f) => sum + f.hunks.length, 0);
    if (totalHunks > 0) {
      const choice = await chooseAction({
        title: pendingFiles.length === 1
          ? t`You have ${totalHunks} local tracked changes in this file`
          : t`You have ${totalHunks} local tracked changes in ${pendingFiles.length} files`,
        message: t`Move them to Overleaf as your suggestions now, or keep them as-is and only track new edits going forward?`,
        confirmLabel: t`Move to Overleaf`,
        alternativeLabel: t`Track new edits only`,
      });
      if (choice === "cancel" || !stillCurrent()) {
        await rollbackStarted();
        return;
      }
      if (choice === "confirm") {
        for (const item of pendingFiles) {
          const currentNow = item.path === ctx.activeFileRef.current
            ? normalizeLf(ctx.sourceRef.current)
            : await invoke<string>("read_project_file", { path: item.path, projectRoot: root })
              .then(normalizeLf)
              .catch(() => null);
          if (!stillCurrent()) {
            await rollbackStarted();
            return;
          }
          if (currentNow !== item.current || reviewMode.baseFor(item.path) !== item.base) {
            showError(t`The file changed while moving edits. Review the updated text and try again.`);
            await rollbackStarted();
            return;
          }
          pausedForToggle.push(item.path);
          ctx.pausedForTogglePathsRef.current.add(item.path);
          const ok = await promoteLocalHunksToOverleaf(
            ctx,
            item.path,
            item.base,
            item.current,
            item.hunks,
            { root, gen },
            { keepPaused: true },
          );
          if (ok) anyPromoted = true;
          if (!ok || !stillCurrent()) {
            await rollbackStarted();
            return;
          }
        }
      } else if (choice === "alternative") {
        if (!stillCurrent()) return;
        const unpromoted = pendingFiles.map((f) => f.path);
        addedUnpromoted = unpromoted.filter((p) => !ctx.unpromotedPathsRef.current.has(p));
        addedHeld = !autoMoveAtStart ? unpromoted.filter((p) => !ctx.heldAgentPathsRef.current.has(p)) : [];
        for (const item of pendingFiles) {
          ctx.unpromotedPathsRef.current.add(item.path);
          if (!autoMoveAtStart) ctx.heldAgentPathsRef.current.add(item.path);
          if (!ctx.holdBaseFingerprintsRef.current.has(item.path)) {
            addedHoldBaseKeys.push(item.path);
          }
          ctx.recordHoldBase(item.path, item.base);
        }
        ctx.persistHeldAgentPaths(root);
        removeOverleafSyncedPaths(unpromoted);
        const pausedOk = await ctx.pauseRealtimePathsRef.current(unpromoted);
        if (!stillCurrent()) {
          rollbackHoldsForAbort();
          return;
        }
        if (!pausedOk) {
          rollbackHolds();
          await rollbackStarted();
          showError(t`Could not pause live editing for all files with local edits. Try again in a moment.`);
          return;
        }
        ctx.bumpExternalChangeGeneration();
      }
    }
    if (!stillCurrent()) {
      rollbackHoldsForAbort();
      return;
    }
    try {
      await ctx.setSyncEnabled(true);
    } catch (reason) {
      rollbackHoldsForAbort();
      if (stillCurrent()) await rollbackStarted();
      throw reason;
    }
  } finally {
    if (ctx.togglingTrackChangesRef.current === toggleToken) {
      ctx.enablingTrackChangesRef.current = false;
      ctx.togglingTrackChangesRef.current = null;
      if (ctx.mountedRef.current) ctx.setTogglingTrackChanges(false);
      for (const p of pausedForToggle) ctx.pausedForTogglePathsRef.current.delete(p);
      if (ctx.projectSessionTokenRef.current === sessionToken && ctx.projectRef.current?.root === root && pausedForToggle.length > 0) {
        ctx.safeResumeRealtimePaths(pausedForToggle, anyPromoted ? { forceFullJoin: true } : undefined);
      }
    }
  }
}
