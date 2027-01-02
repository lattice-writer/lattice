import { t } from "@lingui/core/macro";
import { invoke } from "@tauri-apps/api/core";
import type { RefObject } from "react";
import { noteHostFileWrites } from "../agent/agent-host-writes";
import type { OverleafLink, ProjectSnapshot } from "../app-types";
import { chooseAction, toMessage } from "../app-utils";
import { reviewHunks, type ReviewHunk } from "../history/review-mode-diff";
import { removeOverleafSyncedPaths } from "../history/review-mode-extension";
import { reviewMode } from "../history/review-mode-store";
import { showError, showNotice, showWarning } from "./notify";
import {
  applyUniformLineEnding, detectUniformLineEnding, normalizeLf, sha256Hex, toLocalHunkInputs,
} from "./overleaf-review-helpers";
import type { AcceptExpectation } from "./use-document-store";

type PromoteOutcome =
  | {
    kind: "promoted";
    sentCount: number;
    revertedPlainCount: number;
    acceptedIndices: number[];
    updatedLocalText?: string | null;
    acceptedBaseReplacements?: [number, string][];
  }
  | { kind: "conflicts"; docId: string; remoteText: string; reports: { index: number; status: { kind: string } }[] };

export type PromoteHunksContext = {
  projectRef: RefObject<ProjectSnapshot | null>;
  projectOperationGenerationRef: RefObject<number>;
  projectSessionTokenRef: RefObject<symbol>;
  activeFileRef: RefObject<string>;
  sourceRef: RefObject<string>;
  savedSourceRef: RefObject<string>;
  overleafSyncingRef: RefObject<boolean>;
  overleafSyncSettledRef: RefObject<Promise<void> | null>;
  enablingTrackChangesRef: RefObject<boolean>;
  overleafAvailableRef: RefObject<boolean>;
  overleafReviewActiveRef: RefObject<boolean>;
  promotingPathsRef: RefObject<Map<string, symbol>>;
  pausedForTogglePathsRef: RefObject<Set<string>>;
  externalChangesRef: RefObject<Map<string, symbol>>;
  heldAgentPathsRef: RefObject<Set<string>>;
  unpromotedPathsRef: RefObject<Set<string>>;
  holdBaseFingerprintsRef: RefObject<Map<string, string>>;
  blockedLivePathsRef: RefObject<Set<string>>;
  pauseRealtimePathsRef: RefObject<(paths: readonly string[]) => Promise<boolean>>;
  invalidateParkedProofsRef: RefObject<(paths: readonly string[]) => void>;
  hasInFlightRealtimeOpRef: RefObject<(path: string) => boolean>;
  expectedProjectId: string | null;
  accept: (path: string, content: string, expect: "clean" | AcceptExpectation) => boolean;
  projectGuard: (root: string, generation: number) => () => boolean;
  holdBaseMatches: (path: string, base: string) => boolean;
  persistHeldAgentPaths: (root: string | undefined) => void;
  safeResumeRealtimePaths: (paths: readonly string[], options?: { forceFullJoin?: boolean }) => void;
  refreshOverleafLink: () => void;
  bumpExternalChangeGeneration: () => void;
};

export async function promoteLocalHunksToOverleaf(
  ctx: PromoteHunksContext,
  path: string,
  base: string,
  current: string,
  rawHunks: readonly ReviewHunk[],
  guard?: { root: string; gen: number },
  options?: { keepPaused?: boolean },
): Promise<boolean> {
  const projectRoot = guard?.root ?? ctx.projectRef.current?.root;
  const promoteGen = guard?.gen ?? ctx.projectOperationGenerationRef.current;
  if (!projectRoot || !rawHunks.length) return false;
  const stillCurrent = ctx.projectGuard(projectRoot, promoteGen);
  if (!stillCurrent()) return false;
  if (ctx.promotingPathsRef.current.has(path)) {
    showNotice(t`Already moving edits for this file to Overleaf.`);
    return false;
  }
  if (ctx.hasInFlightRealtimeOpRef.current(path)) {
    showNotice(t`An edit is still on its way to Overleaf. Try again in a moment.`);
    return false;
  }
  const promoteToken = Symbol();
  const sessionToken = ctx.projectSessionTokenRef.current;
  const expectedProjectId = ctx.expectedProjectId;
  ctx.promotingPathsRef.current.set(path, promoteToken);
  removeOverleafSyncedPaths([path]);
  let invokedRemotePromote = false;
  const tokenBefore = ctx.externalChangesRef.current.get(path);
  const currentLf = normalizeLf(current);
  const hunks = toLocalHunkInputs(base, currentLf, rawHunks);
  const run = async (resolution: "keepMineAsSuggestion" | "keepTheirs" | "keepBoth" | null) =>
    invoke<PromoteOutcome>("overleaf_promote_hunks", {
      projectRoot, path, base, current: currentLf, hunks, resolution,
    });
  try {
    if (ctx.overleafSyncingRef.current && ctx.overleafSyncSettledRef.current) {
      await ctx.overleafSyncSettledRef.current;
      if (!stillCurrent()) return false;
    }
    const pausedOk = await ctx.pauseRealtimePathsRef.current([path]);
    if (!stillCurrent()) return false;
    if (!pausedOk) {
      showError(t`Could not pause live editing for this file. Try again in a moment.`);
      return false;
    }
    const preText = path === ctx.activeFileRef.current
      ? normalizeLf(ctx.sourceRef.current)
      : await invoke<string>("read_project_file", { path, projectRoot }).then(normalizeLf).catch(() => null);
    if (!stillCurrent()) return false;
    if (preText !== currentLf || reviewMode.baseFor(path) !== base) {
      showError(t`The file changed while moving edits. Review the updated text and try again.`);
      return false;
    }
    const verifyExternalSyncActive = async (): Promise<boolean> => {
      if (ctx.enablingTrackChangesRef.current) {
        if (!ctx.overleafAvailableRef.current) {
          showError(t`Overleaf Review sync became unavailable while moving edits. Review the document and try again.`);
          return false;
        }
        return true;
      }
      if (!ctx.overleafReviewActiveRef.current) {
        showError(t`Overleaf Review sync is no longer active. Turn it back on before moving edits.`);
        return false;
      }
      let latestLink: OverleafLink | null;
      try {
        latestLink = await invoke<OverleafLink | null>("overleaf_link");
      } catch (err) {
        if (!stillCurrent()) return false;
        showError(t`Could not verify Overleaf Review sync state: ${toMessage(err)}`);
        return false;
      }
      if (!stillCurrent()) return false;
      if (
        !expectedProjectId
        || !latestLink
        || latestLink.projectId !== expectedProjectId
        || !latestLink.syncTrackChanges
      ) {
        ctx.refreshOverleafLink();
        showNotice(t`Overleaf Review sync was turned off. No edits were sent to Overleaf.`);
        return false;
      }
      return true;
    };
    if (!await verifyExternalSyncActive()) return false;
    invokedRemotePromote = true;
    let outcome = await run(null);
    if (!stillCurrent()) return false;
    if (outcome.kind === "conflicts") {
      const overlaps = outcome.reports.filter((r) => r.status.kind === "overlapsCoauthorSuggestion").length;
      const diverged = outcome.reports.filter((r) => r.status.kind === "divergedFromRemote").length;
      const message = overlaps > 0 && diverged > 0
        ? t`${overlaps} edit(s) overlap an open Overleaf suggestion and ${diverged} diverged from Overleaf’s text. Choose how to resolve. (Cancel keeps Overleaf unchanged and leaves your local edits to reject or adjust.)`
        : overlaps > 0
          ? t`${overlaps} edit(s) overlap an open Overleaf suggestion (including co-author suggestions). Choose how to resolve. (Cancel keeps Overleaf unchanged and leaves your local edits to reject or adjust.)`
          : t`${outcome.reports.length} edit(s) differ from Overleaf’s current text (or are already synced as plain text). Choose how to resolve.`;
      const choice = await chooseAction({
        title: t`Resolve Overleaf Review conflict`,
        message,
        confirmLabel: t`Keep mine as suggestion`,
        secondaryAlternativeLabel: t`Keep theirs`,
        alternativeLabel: t`Keep both`,
      });
      if (choice === "cancel" || !stillCurrent()) return false;
      if (!await verifyExternalSyncActive()) return false;
      const currentNow = path === ctx.activeFileRef.current
        ? normalizeLf(ctx.sourceRef.current)
        : await invoke<string>("read_project_file", { path, projectRoot }).then(normalizeLf).catch(() => null);
      if (!stillCurrent()) return false;
      if (!await verifyExternalSyncActive()) return false;
      if (currentNow !== currentLf || reviewMode.baseFor(path) !== base) {
        showError(t`The file changed while moving edits. Review the updated text and try again.`);
        return false;
      }
      const resolution = choice === "confirm"
        ? "keepMineAsSuggestion"
        : choice === "secondary"
          ? "keepTheirs"
          : "keepBoth";
      invokedRemotePromote = true;
      outcome = await run(resolution);
      if (!stillCurrent()) return false;
    }
    if (outcome.kind === "promoted") {
      let diskNow: string | null = null;
      if (path !== ctx.activeFileRef.current) {
        diskNow = await invoke<string>("read_project_file", { path, projectRoot }).catch(() => null);
        if (!stillCurrent()) return false;
        if (diskNow === null || normalizeLf(diskNow) !== currentLf) {
          showError(t`Moved edits to Overleaf, but the local file changed meanwhile. Review the refreshed document.`);
          return false;
        }
      }
      const textUnchanged = path !== ctx.activeFileRef.current || normalizeLf(ctx.sourceRef.current) === currentLf;
      const baseUnchanged = reviewMode.baseFor(path) === base;
      if (!textUnchanged || !baseUnchanged) {
        showError(t`Moved edits to Overleaf, but the local file changed meanwhile. Review the refreshed document.`);
        return false;
      }
      const normalizedUpdated = outcome.updatedLocalText != null ? normalizeLf(outcome.updatedLocalText) : null;
      const nextText = normalizedUpdated ?? currentLf;
      if (normalizedUpdated != null) {
        const wasActive = path === ctx.activeFileRef.current;
        const rawSourceBeforeWrite = ctx.sourceRef.current;
        const endingSource = wasActive ? rawSourceBeforeWrite : (diskNow ?? currentLf);
        const contentToWrite = applyUniformLineEnding(normalizedUpdated, detectUniformLineEnding(endingSource));
        const expectedContent = wasActive ? ctx.savedSourceRef.current : (diskNow ?? currentLf);
        try {
          await invoke("write_project_file", {
            projectRoot,
            path,
            content: contentToWrite,
            expectedContent,
          });
        } catch (writeErr) {
          showError(t`Moved edits to Overleaf, but could not update the local file: ${toMessage(writeErr)}`);
          return false;
        }
        if (!stillCurrent()) return false;
        noteHostFileWrites(projectRoot, [path]);
        if (path === ctx.activeFileRef.current) {
          const accepted = wasActive
            ? ctx.accept(path, contentToWrite, { text: rawSourceBeforeWrite, saved: expectedContent })
            : ctx.accept(path, contentToWrite, "clean");
          if (!accepted) {
            showError(t`Moved edits to Overleaf, but the open editor changed before applying the update.`);
            return false;
          }
        }
      }
      const baseMatchedHold = !ctx.blockedLivePathsRef.current.has(path) || ctx.holdBaseMatches(path, base);
      const repByIndex = new Map<number, string>(
        (outcome.acceptedBaseReplacements ?? []).map(([idx, rep]) => [idx, normalizeLf(rep)]),
      );
      const accepted = outcome.acceptedIndices
        .map((idx) => ({ idx, hunk: rawHunks[idx] }))
        .filter((entry): entry is { idx: number; hunk: ReviewHunk } => Boolean(entry.hunk))
        .sort((a, b) => b.hunk.baseFrom - a.hunk.baseFrom || b.idx - a.idx);
      let nextBase = base;
      for (const { idx, hunk } of accepted) {
        const replacement = repByIndex.get(idx) ?? currentLf.slice(hunk.from, hunk.to);
        nextBase = nextBase.slice(0, hunk.baseFrom) + replacement + nextBase.slice(hunk.baseTo);
      }
      if (accepted.length > 0) {
        reviewMode.pushBase(path, nextBase);
        if (ctx.blockedLivePathsRef.current.has(path) && baseMatchedHold) {
          ctx.holdBaseFingerprintsRef.current.set(path, sha256Hex(nextBase));
          ctx.persistHeldAgentPaths(projectRoot);
        }
      }
      if (
        outcome.acceptedIndices.length === rawHunks.length
        && reviewHunks(nextBase, nextText).length === 0
        && ctx.externalChangesRef.current.get(path) === tokenBefore
        && baseMatchedHold
      ) {
        ctx.heldAgentPathsRef.current.delete(path);
        ctx.unpromotedPathsRef.current.delete(path);
        ctx.holdBaseFingerprintsRef.current.delete(path);
        ctx.persistHeldAgentPaths(projectRoot);
        ctx.externalChangesRef.current.delete(path);
        ctx.bumpExternalChangeGeneration();
      }
      if (outcome.sentCount > 0) {
        showNotice(t`Moved ${outcome.sentCount} edit(s) to Overleaf as suggestions`);
      }
      return true;
    }
    showError(t`The file changed while moving edits. Review the updated text and try again.`);
    return false;
  } catch (reason) {
    if (stillCurrent()) showError(t`Could not move edits to Overleaf: ${toMessage(reason)}`);
    return false;
  } finally {
    if (ctx.promotingPathsRef.current.get(path) === promoteToken) {
      ctx.promotingPathsRef.current.delete(path);
      if (ctx.projectSessionTokenRef.current === sessionToken && ctx.projectRef.current?.root === projectRoot) {
        if (invokedRemotePromote) {
          ctx.invalidateParkedProofsRef.current([path]);
        }
        if (!options?.keepPaused) {
          ctx.safeResumeRealtimePaths([path], invokedRemotePromote ? { forceFullJoin: true } : undefined);
        }
      }
    }
  }
}

export type MoveAllAgentEditsContext = PromoteHunksContext & {
  movingAllAgentEditsRef: RefObject<symbol | null>;
  togglingTrackChangesRef: RefObject<symbol | null>;
};

export async function moveAllAgentEditsToOverleaf(ctx: MoveAllAgentEditsContext): Promise<void> {
  if (ctx.movingAllAgentEditsRef.current !== null) return;
  const moveToken = Symbol();
  const root = ctx.projectRef.current?.root;
  const gen = ctx.projectOperationGenerationRef.current;
  if (!root || reviewMode.get().root !== root || !ctx.overleafReviewActiveRef.current || ctx.togglingTrackChangesRef.current !== null) return;
  const stillCurrent = ctx.projectGuard(root, gen);
  if (!reviewMode.get().active) {
    showNotice(t`Turn on Track changes to review held edits before moving them.`);
    return;
  }
  const canContinue = () => (
    stillCurrent()
    && ctx.overleafReviewActiveRef.current
    && ctx.togglingTrackChangesRef.current === null
    && reviewMode.get().active
  );
  ctx.movingAllAgentEditsRef.current = moveToken;
  try {
    const paths = new Set<string>([...ctx.blockedLivePathsRef.current]);
    for (const path of paths) {
      if (!canContinue()) return;
      if (ctx.promotingPathsRef.current.has(path) || ctx.pausedForTogglePathsRef.current.has(path)) continue;
      const tokenBefore = ctx.externalChangesRef.current.get(path);
      const base = reviewMode.baseFor(path);
      if (base === null) {
        ctx.heldAgentPathsRef.current.delete(path);
        ctx.unpromotedPathsRef.current.delete(path);
        ctx.holdBaseFingerprintsRef.current.delete(path);
        ctx.persistHeldAgentPaths(root);
        ctx.safeResumeRealtimePaths([path]);
        ctx.bumpExternalChangeGeneration();
        continue;
      }
      let current: string | null = null;
      let snapshotSource: string | null = null;
      if (path === ctx.activeFileRef.current) {
        snapshotSource = ctx.sourceRef.current;
        current = normalizeLf(snapshotSource);
        if (ctx.externalChangesRef.current.has(path)) {
          const disk = await invoke<string>("read_project_file", { path, projectRoot: root })
            .then(normalizeLf)
            .catch(() => null);
          if (!canContinue()) return;
          if (ctx.promotingPathsRef.current.has(path) || ctx.pausedForTogglePathsRef.current.has(path)) continue;
          if (disk === null || disk !== current) {
            showNotice(t`The file is reloading from disk. Try again in a moment.`);
            continue;
          }
        }
      } else {
        try {
          current = normalizeLf(await invoke<string>("read_project_file", { path, projectRoot: root }));
        } catch (err) {
          if (!canContinue()) return;
          const stat = await invoke<{ exists?: boolean }>("stat_project_file", { path }).catch(() => null);
          if (!canContinue()) return;
          if (
            stat?.exists === false
            && !ctx.promotingPathsRef.current.has(path)
            && !ctx.pausedForTogglePathsRef.current.has(path)
            && ctx.activeFileRef.current !== path
            && ctx.externalChangesRef.current.get(path) === tokenBefore
          ) {
            ctx.heldAgentPathsRef.current.delete(path);
            ctx.unpromotedPathsRef.current.delete(path);
            ctx.holdBaseFingerprintsRef.current.delete(path);
            ctx.persistHeldAgentPaths(root);
            ctx.safeResumeRealtimePaths([path]);
            ctx.bumpExternalChangeGeneration();
          } else if (stat?.exists !== false && canContinue()) {
            showError(t`Could not read “${path}”: ${toMessage(err)}`);
          }
          continue;
        }
      }
      if (!canContinue()) return;
      if (current === null || ctx.promotingPathsRef.current.has(path) || ctx.pausedForTogglePathsRef.current.has(path)) continue;
      const hunks = reviewHunks(base, current);
      if (hunks.length) {
        await promoteLocalHunksToOverleaf(ctx, path, base, current, hunks, { root, gen });
        if (!canContinue()) return;
      } else if (
        reviewMode.baseFor(path) === base
        && (path !== ctx.activeFileRef.current || (ctx.sourceRef.current === snapshotSource && ctx.sourceRef.current === ctx.savedSourceRef.current))
        && ctx.externalChangesRef.current.get(path) === tokenBefore
      ) {
        if (ctx.holdBaseMatches(path, base)) {
          ctx.heldAgentPathsRef.current.delete(path);
          ctx.unpromotedPathsRef.current.delete(path);
          ctx.holdBaseFingerprintsRef.current.delete(path);
          ctx.externalChangesRef.current.delete(path);
          ctx.persistHeldAgentPaths(root);
          ctx.safeResumeRealtimePaths([path]);
          ctx.bumpExternalChangeGeneration();
        } else {
          showWarning(t`“${path}” has edits that were accepted locally or made while Track changes was off. Turn off Overleaf Review sync or resolve it in Overleaf before resuming live sync.`);
        }
      }
    }
  } finally {
    if (ctx.movingAllAgentEditsRef.current === moveToken) {
      ctx.movingAllAgentEditsRef.current = null;
    }
  }
}
