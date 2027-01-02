/**
 * Lifecycle helpers for Overleaf realtime document ownership: retrying failed
 * cancellation leaves, pausing live documents before REST/Track Changes work,
 * and reconciling sends whose acknowledgement went missing.
 */
import { i18n } from "@lingui/core";
import { msg } from "@lingui/core/macro";
import { invoke } from "@tauri-apps/api/core";
import type { RefObject } from "react";
import type { OtDocument, OtOp } from "./ot";
import type { DocumentProof } from "./overleaf-document-proof";
import { isOwnUpdate, type CommentRange, type JoinedDoc, type TrackedChange } from "./overleaf-realtime-model";
import type { Suggester } from "./overleaf-suggestions";

export interface PendingCancelLeave {
  projectRoot: string;
  receipt: string;
  drop: number;
  epoch: number;
}

export interface RealtimeLifecycleRefs {
  connectionRoot: RefObject<string | null>;
  drops: RefObject<number>;
  connectionEpoch: RefObject<number>;
  publicId: RefObject<string | null>;
  docId: RefObject<string | null>;
  documents: RefObject<Map<string, OtDocument>>;
  joining: RefObject<Map<string, Set<Promise<boolean>>>>;
  leaving: RefObject<Map<string, Promise<boolean>>>;
  reconciling: RefObject<Map<string, object>>;
  uncertain: RefObject<Set<string>>;
  resyncing: RefObject<Set<string>>;
  pendingCancelLeaves: RefObject<Map<string, PendingCancelLeave>>;
  pendingResumePaths: RefObject<Set<string>>;
  suspendedPaths: RefObject<Set<string>>;
  unsentText: RefObject<string | null>;
  pathsByDocId: RefObject<Map<string, string>>;
  proofOf: (doc: OtDocument) => DocumentProof;
  onNotice: (message: string) => void;
  onLeaveLive?: (paths: readonly string[]) => void;
  publishLivePaths: () => void;
  publishUnacknowledged: () => void;
  stopDocument: () => void;
  bumpReloadNonce: () => void;
  release: (id: string) => void;
  releaseIfDone: (id: string, doc: OtDocument) => void;
  resyncIfDue: (id: string) => void;
  setDetail: (detail: string | null) => void;
  patchOpenDoc: (
    id: string,
    patch: (current: { id: string; comments: CommentRange[]; changes: TrackedChange[] }) => { comments: CommentRange[]; changes: TrackedChange[] },
  ) => void;
  deliverRemoteText: (
    id: string,
    text: string,
    baseContent: string,
    opts: { ops?: OtOp[]; carryTyping?: boolean },
  ) => void;
  shiftAnchors: (id: string, ops: OtOp[], by?: Suggester | null) => void;
  flush: (id: string | null, send: { version: number; ops: OtOp[]; tracked?: boolean } | null) => Promise<void>;
  resendAfterReplay: (id: string, doc: OtDocument) => void;
}

/** Retry a previously failed cancellation leave for `id` on the same connection. */
export async function retryCancelLeaveFor(
  id: string,
  refs: Pick<
    RealtimeLifecycleRefs,
    "connectionRoot" | "drops" | "connectionEpoch" | "pendingCancelLeaves" | "publishLivePaths" | "onNotice"
  >,
): Promise<boolean> {
  const entry = refs.pendingCancelLeaves.current.get(id);
  if (!entry) return true;
  if (
    refs.connectionRoot.current !== entry.projectRoot
    || refs.drops.current !== entry.drop
    || refs.connectionEpoch.current !== entry.epoch
  ) {
    refs.pendingCancelLeaves.current.delete(id);
    refs.publishLivePaths();
    return true;
  }
  try {
    await invoke("overleaf_rt_leave_doc", {
      projectRoot: entry.projectRoot,
      docId: id,
      receipt: entry.receipt,
      checkpoint: null,
    });
    if (refs.pendingCancelLeaves.current.get(id)?.receipt === entry.receipt) {
      refs.pendingCancelLeaves.current.delete(id);
      refs.publishLivePaths();
    }
    return true;
  } catch (reason) {
    if (
      refs.connectionRoot.current === entry.projectRoot
      && refs.drops.current === entry.drop
      && refs.connectionEpoch.current === entry.epoch
    ) {
      refs.onNotice(
        i18n._(msg`Could not hand this file back to Overleaf sync (${String(reason)}). Syncing remains paused for this file.`),
      );
      return false;
    }
    if (refs.pendingCancelLeaves.current.get(id)?.receipt === entry.receipt) {
      refs.pendingCancelLeaves.current.delete(id);
      refs.publishLivePaths();
    }
    return true;
  }
}

/**
 * Pause live OT for `paths` without queuing an ordinary REST sync. Returns
 * `false` if any leave failed or remains owned/joining/pending-cancel-leave.
 */
export async function pauseRealtimePaths(
  paths: readonly string[],
  projectRoot: string | null | undefined,
  activeFile: string | null | undefined,
  refs: Pick<
    RealtimeLifecycleRefs,
    | "connectionRoot"
    | "drops"
    | "connectionEpoch"
    | "documents"
    | "joining"
    | "leaving"
    | "pendingCancelLeaves"
    | "pendingResumePaths"
    | "suspendedPaths"
    | "unsentText"
    | "pathsByDocId"
    | "onLeaveLive"
    | "onNotice"
    | "publishLivePaths"
    | "stopDocument"
    | "bumpReloadNonce"
    | "release"
  >,
): Promise<boolean> {
  if (!projectRoot || !paths.length) return true;
  const targetSet = new Set(paths);
  for (const path of paths) {
    refs.pendingResumePaths.current.delete(path);
    refs.suspendedPaths.current.add(path);
  }
  refs.onLeaveLive?.(paths);
  if (activeFile && targetSet.has(activeFile)) {
    refs.unsentText.current = null;
    refs.stopDocument();
    refs.bumpReloadNonce();
  }
  const stillOwned = () => [...refs.documents.current.keys()].some((id) => {
    const docPath = refs.pathsByDocId.current.get(id);
    return Boolean(docPath && targetSet.has(docPath));
  });
  const stillJoining = () => [...refs.joining.current.entries()].some(([id, set]) => {
    const docPath = refs.pathsByDocId.current.get(id);
    return set.size > 0 && Boolean(docPath && targetSet.has(docPath));
  });
  const stillPendingCancelLeave = () => [...refs.pendingCancelLeaves.current.keys()].some((id) => {
    const docPath = refs.pathsByDocId.current.get(id);
    return Boolean(docPath && targetSet.has(docPath));
  });
  let allLeavesOk = true;
  for (let pass = 0; pass < 4; pass += 1) {
    // Wait for any in-flight join or cancel-leave on a doc before starting a
    // new release so we never race a stale receipt against a newer join.
    for (const [id, doc] of refs.documents.current.entries()) {
      const docPath = refs.pathsByDocId.current.get(id);
      if (
        docPath
        && targetSet.has(docPath)
        && doc.settled
        && !refs.leaving.current.has(id)
        && !refs.joining.current.get(id)?.size
        && !refs.pendingCancelLeaves.current.has(id)
      ) {
        refs.release(id);
      }
    }
    const pendingLeaves: Promise<boolean>[] = [];
    for (const [id, leavePromise] of refs.leaving.current.entries()) {
      const docPath = refs.pathsByDocId.current.get(id);
      if (docPath && targetSet.has(docPath)) {
        pendingLeaves.push(leavePromise);
      }
    }
    const pendingJoins: Promise<boolean>[] = [];
    for (const [id, joinSet] of refs.joining.current.entries()) {
      const docPath = refs.pathsByDocId.current.get(id);
      if (docPath && targetSet.has(docPath)) {
        pendingJoins.push(...joinSet);
      }
    }
    const pendingCancels: Promise<boolean>[] = [];
    for (const id of [...refs.pendingCancelLeaves.current.keys()]) {
      const docPath = refs.pathsByDocId.current.get(id);
      if (docPath && targetSet.has(docPath)) {
        pendingCancels.push(retryCancelLeaveFor(id, refs));
      }
    }
    if (!pendingLeaves.length && !pendingJoins.length && !pendingCancels.length) break;
    const [leaveResults, joinResults, cancelResults] = await Promise.all([
      Promise.all(pendingLeaves),
      Promise.all(pendingJoins),
      Promise.all(pendingCancels),
    ]);
    if (!leaveResults.every(Boolean) || !joinResults.every(Boolean) || !cancelResults.every(Boolean)) {
      allLeavesOk = false;
      break;
    }
  }
  return allLeavesOk
    && !stillOwned()
    && !stillJoining()
    && !stillPendingCancelLeave()
    && paths.every((p) => refs.suspendedPaths.current.has(p));
}

/**
 * Ask the server to replay from the last trusted version after a send's
 * acknowledgement went missing, serialized with `joining`/`leaving`.
 */
export function reconcileUnknownDoc(id: string, refs: RealtimeLifecycleRefs): Promise<boolean> {
  const doc = refs.documents.current.get(id);
  const projectRoot = refs.connectionRoot.current;
  if (refs.reconciling.current.has(id) || !doc || !refs.uncertain.current.has(id) || !projectRoot) {
    return Promise.resolve(true);
  }
  const joinDrop = refs.drops.current;
  const joinEpoch = refs.connectionEpoch.current;
  const sameConnection = () => (
    refs.connectionRoot.current === projectRoot
    && refs.drops.current === joinDrop
    && refs.connectionEpoch.current === joinEpoch
  );
  const priorJoins = [...(refs.joining.current.get(id) ?? [])];
  const receipt = crypto.randomUUID();
  const token = {};
  refs.reconciling.current.set(id, token);
  const task: Promise<boolean> = (async (): Promise<boolean> => {
    try {
      if (priorJoins.length > 0) {
        await Promise.allSettled(priorJoins);
        if (!sameConnection() || refs.documents.current.get(id) !== doc || !refs.uncertain.current.has(id)) {
          return true;
        }
      }
      const pendingLeave = refs.leaving.current.get(id);
      if (pendingLeave) {
        if (!await pendingLeave) return true;
        if (!sameConnection() || refs.documents.current.get(id) !== doc || !refs.uncertain.current.has(id)) {
          return true;
        }
      }
      if (refs.pendingCancelLeaves.current.has(id)) {
        if (!await retryCancelLeaveFor(id, refs)) return true;
        if (!sameConnection() || refs.documents.current.get(id) !== doc || !refs.uncertain.current.has(id)) {
          return true;
        }
      }
      const joined = await invoke<JoinedDoc>("overleaf_rt_join_doc", {
        projectRoot, docId: id, fromVersion: doc.version, receipt,
      });
      if (!sameConnection()) return true;
      const currentDoc = refs.documents.current.get(id);
      if (!currentDoc) {
        try {
          await invoke("overleaf_rt_leave_doc", { projectRoot, docId: id, receipt, checkpoint: null });
          if (refs.pendingCancelLeaves.current.get(id)?.receipt === receipt) {
            refs.pendingCancelLeaves.current.delete(id);
            refs.publishLivePaths();
          }
          return true;
        } catch (reason) {
          if (!sameConnection()) return true;
          refs.pendingCancelLeaves.current.set(id, { projectRoot, receipt, drop: joinDrop, epoch: joinEpoch });
          refs.publishLivePaths();
          refs.onNotice(
            i18n._(msg`Could not hand this file back to Overleaf sync (${String(reason)}). Syncing remains paused for this file.`),
          );
          return false;
        }
      }
      if (currentDoc !== doc) {
        refs.proofOf(currentDoc).receipt = receipt;
        return true;
      }
      refs.proofOf(doc).receipt = receipt;
      if (!joined.resumed) return true;
      const caughtUp = joined.caughtUp ?? [];
      if (!refs.publicId.current && caughtUp.length) {
        if (refs.docId.current === id) {
          refs.setDetail(i18n._(msg`Overleaf replayed updates before Lattice could identify this connection. Syncing remains paused for this file.`));
        }
        return true;
      }
      const sawOurUpdate = caughtUp.some((update) => isOwnUpdate(update.source, refs.publicId.current, doc.submittedVia));
      const baseContent = doc.text;
      const result = refs.proofOf(doc).replay(doc, caughtUp, refs.publicId.current, refs.resyncing.current.has(id));
      refs.shiftAnchors(id, result.applied);
      if (refs.docId.current === id) {
        refs.patchOpenDoc(id, (current) => ({ comments: joined.comments ?? current.comments, changes: joined.changes ?? current.changes }));
        refs.deliverRemoteText(id, result.text, baseContent, { ops: result.applied, carryTyping: true });
      }
      if (result.send) void refs.flush(id, result.send);
      else refs.resendAfterReplay(id, doc);
      if (sawOurUpdate || doc.settled) {
        refs.uncertain.current.delete(id);
        refs.publishLivePaths();
        if (refs.docId.current === id) refs.setDetail(null);
      }
      refs.publishUnacknowledged();
      refs.releaseIfDone(id, doc);
      refs.resyncIfDue(id);
      return true;
    } catch {
      return true;
    } finally {
      if (refs.reconciling.current.get(id) === token) refs.reconciling.current.delete(id);
    }
  })();
  let set = refs.joining.current.get(id);
  if (!set) {
    set = new Set();
    refs.joining.current.set(id, set);
  }
  set.add(task);
  void task.finally(() => {
    const currentSet = refs.joining.current.get(id);
    if (currentSet) {
      currentSet.delete(task);
      if (currentSet.size === 0) refs.joining.current.delete(id);
    }
  });
  return task;
}
