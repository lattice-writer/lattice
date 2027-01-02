/**
 * Open-document join workflow for Overleaf realtime editing: waits for prior
 * joins/leaves, joins (or resumes from a held/parked proof), handles mid-join
 * cancellation with `checkpoint: null`, and replays buffered updates.
 */
import { i18n } from "@lingui/core";
import { msg } from "@lingui/core/macro";
import { invoke } from "@tauri-apps/api/core";
import type { RefObject } from "react";
import { toMessage } from "../app-utils";
import { OtDocument, type OtOp } from "./ot";
import { joinDelivery, type DocumentProofs } from "./overleaf-document-proof";
import { retryCancelLeaveFor, type PendingCancelLeave } from "./overleaf-realtime-lifecycle";
import {
  isOwnUpdate, retrying, unprovenJoin,
  type CommentRange, type DocUpdateEvent, type JoinedDoc, type TrackedChange,
} from "./overleaf-realtime-model";
import type { Suggester } from "./overleaf-suggestions";

const RESYNC_RETRY_MS = 2_000;

export interface StartDocJoinParams {
  id: string;
  activeFile: string;
  wasOpen: boolean;
  isCancelled: () => boolean;
  isHeldOrSuspended: (path: string) => boolean;
  pendingUpdates: DocUpdateEvent[];
  pendingByDocument: Map<string, DocUpdateEvent[]>;
  connectionRoot: RefObject<string | null>;
  drops: RefObject<number>;
  connectionEpoch: RefObject<number>;
  publicId: RefObject<string | null>;
  docId: RefObject<string | null>;
  documents: RefObject<Map<string, OtDocument>>;
  joining: RefObject<Map<string, Set<Promise<boolean>>>>;
  leaving: RefObject<Map<string, Promise<boolean>>>;
  pendingCancelLeaves: RefObject<Map<string, PendingCancelLeave>>;
  forceFullJoinDocIds: RefObject<Set<string>>;
  resyncing: RefObject<Set<string>>;
  uncertain: RefObject<Set<string>>;
  proofs: RefObject<DocumentProofs>;
  pathsByDocId: RefObject<Map<string, string>>;
  onNotice: (message: string) => void;
  setDetail: (detail: string | null) => void;
  publishLivePaths: () => void;
  publishUnacknowledged: () => void;
  markOutcomeUnknown: (id: string, reason: unknown) => void;
  dropDocument: (id: string, message: string) => void;
  flush: (id: string | null, send: { version: number; ops: OtOp[]; tracked?: boolean } | null) => Promise<void>;
  resendAfterReplay: (id: string, doc: OtDocument) => void;
  setOpenDoc: (doc: { id: string; comments: CommentRange[]; changes: TrackedChange[] } | null) => void;
  shiftAnchors: (id: string, ops: OtOp[], by?: Suggester | null) => void;
  deliverRemoteText: (
    id: string,
    text: string,
    baseContent: string,
    opts: { ops?: OtOp[]; carryTyping?: boolean },
  ) => void;
}

export function startRealtimeDocJoin(params: StartDocJoinParams): void {
  const {
    id, activeFile, wasOpen, isCancelled, isHeldOrSuspended, pendingUpdates, pendingByDocument,
    connectionRoot, drops, connectionEpoch, publicId, docId, documents, joining, leaving,
    pendingCancelLeaves, forceFullJoinDocIds, resyncing, uncertain, proofs, pathsByDocId,
    onNotice, setDetail, publishLivePaths, publishUnacknowledged, markOutcomeUnknown,
    dropDocument, flush, resendAfterReplay, setOpenDoc, shiftAnchors, deliverRemoteText,
  } = params;
  const proofOf = (doc: OtDocument) => proofs.current.of(doc);
  const initialCurrent = documents.current.get(id);
  const initialResync = wasOpen && resyncing.current.has(id) && initialCurrent?.settled === true;
  const initialReplacedText = initialResync && initialCurrent ? initialCurrent.text : null;
  let resync = false;
  let replacedText: string | null = null;
  let held: OtDocument | undefined;
  let parkedAt: number | undefined;
  const joiningRoot = connectionRoot.current;
  if (!joiningRoot) {
    setDetail(i18n._(msg`The Overleaf project connection is no longer active.`));
    return;
  }
  const receipt = crypto.randomUUID();
  const joinDrop = drops.current;
  const joinEpoch = connectionEpoch.current;
  const sameConnection = () => (
    connectionRoot.current === joiningRoot
    && drops.current === joinDrop
    && connectionEpoch.current === joinEpoch
  );
  const priorJoins = [...(joining.current.get(id) ?? [])];
  const pauseUnproven = ([reason, message]: [string, string]) => {
    markOutcomeUnknown(id, reason);
    setDetail(message);
  };
  let usedFullJoin = false;
  const joinTask: Promise<boolean> = (async () => {
    if (priorJoins.length > 0) {
      await Promise.allSettled(priorJoins);
      if (isCancelled() || !sameConnection()) {
        return null;
      }
    }
    const pendingLeave = leaving.current.get(id);
    if (pendingLeave) {
      if (!await pendingLeave) throw new Error(i18n._(msg`The previous Overleaf document could not be released. Syncing remains paused.`));
    }
    if (pendingCancelLeaves.current.has(id)) {
      if (!await retryCancelLeaveFor(id, {
        connectionRoot, drops, connectionEpoch, pendingCancelLeaves, publishLivePaths, onNotice,
      })) {
        throw new Error(i18n._(msg`The previous Overleaf document could not be released. Syncing remains paused.`));
      }
    }
    if (isCancelled() || !sameConnection()) {
      return null;
    }
    const current = documents.current.get(id);
    resync = resyncing.current.has(id) && (current?.settled === true || (initialResync && !current));
    const wantFullJoin = forceFullJoinDocIds.current.has(id) || resync;
    usedFullJoin = wantFullJoin;
    replacedText = resync ? (current?.text ?? initialReplacedText) : null;
    held = wantFullJoin ? undefined : current;
    if (wantFullJoin) proofs.current.unpark(id);
    parkedAt = held || wantFullJoin ? undefined : proofs.current.parkedAt(id);
    return retrying(() => (isCancelled() ? Promise.resolve(null) : invoke<JoinedDoc>("overleaf_rt_join_doc", {
      projectRoot: joiningRoot, docId: id, fromVersion: held?.version ?? parkedAt ?? null, receipt,
    })), RESYNC_RETRY_MS, (reason) => {
      if (resync && !isCancelled()) setDetail(String(reason));
      return resync && !isCancelled();
    });
  })().then((joined): Promise<boolean> | boolean => {
    if (!joined) return true;
    if (!sameConnection()) {
      if (pendingByDocument.get(id) === pendingUpdates) pendingByDocument.delete(id);
      return true;
    }
    if (isCancelled() || isHeldOrSuspended(activeFile)) {
      if (pendingByDocument.get(id) === pendingUpdates) pendingByDocument.delete(id);
      const existing = documents.current.get(id);
      if (!existing) {
        return invoke("overleaf_rt_leave_doc", { projectRoot: joiningRoot, docId: id, receipt, checkpoint: null })
          .then(
            () => {
              if (pendingCancelLeaves.current.get(id)?.receipt === receipt) {
                pendingCancelLeaves.current.delete(id);
                publishLivePaths();
              }
              return true;
            },
            (reason) => {
              if (!sameConnection()) {
                return true;
              }
              pendingCancelLeaves.current.set(id, { projectRoot: joiningRoot, receipt, drop: joinDrop, epoch: joinEpoch });
              publishLivePaths();
              onNotice(
                i18n._(msg`Could not hand this file back to Overleaf sync (${String(reason)}). Syncing remains paused for this file.`),
              );
              return false;
            },
          );
      }
      // Rust's `overleaf_rt_join_doc` already overwrote `join_receipts[docId]`
      // with `receipt`; keep the owned document's proof in lockstep.
      proofOf(existing).receipt = receipt;
      return true;
    }
    let text = joined.text;
    const heldProof = held && proofOf(held);
    if (heldProof) heldProof.receipt = receipt;
    if (held) documents.current.set(id, held);
    if (held && !held.settled && !joined.resumed) {
      pauseUnproven(unprovenJoin("noReplay", activeFile));
      return true;
    }
    const heldShared = held && !joined.resumed && held.settled ? heldProof?.localCopy(held)?.text ?? null : null;
    const resumedLeft = parkedAt === undefined ? null : proofs.current.resume(id, joined, publicId.current, receipt);
    if (held && joined.resumed) {
      const caughtUp = joined.caughtUp ?? [];
      if (held.waiting && !publicId.current && caughtUp.length) {
        pauseUnproven(unprovenJoin("noPublicId", activeFile));
        return true;
      }
      const heldSubmittedVia = held.submittedVia;
      const sawOurUpdate = caughtUp.some((update) => isOwnUpdate(update.source, publicId.current, heldSubmittedVia));
      const result = proofOf(held).replay(held, caughtUp, publicId.current, resyncing.current.has(id));
      text = result.text;
      if (result.send) void flush(id, result.send);
      else resendAfterReplay(id, held);
      if (held.settled || sawOurUpdate) uncertain.current.delete(id);
    } else if (resumedLeft) {
      documents.current.set(id, resumedLeft);
      text = resumedLeft.text;
    } else {
      proofs.current.unpark(id);
      const doc = held ?? new OtDocument(joined.text, joined.version);
      doc.reset(joined.text, joined.version);
      proofs.current.start(doc, receipt);
      documents.current.set(id, doc);
      uncertain.current.delete(id);
      resyncing.current.delete(id);
    }
    const ownsBuffer = pendingByDocument.get(id) === pendingUpdates;
    const buffered = ownsBuffer ? pendingUpdates.splice(0) : [];
    if (ownsBuffer) pendingByDocument.delete(id);
    const joinedDocument = documents.current.get(id);
    const bufferedApplied: [OtOp[], Suggester | null][] = [];
    if (joinedDocument) {
      buffered.sort((left, right) => left.version - right.version);
      try {
        for (const update of buffered) {
          const result = proofOf(joinedDocument).remote(joinedDocument, update.ops, update.version);
          text = result.text;
          if (result.applied.length) bufferedApplied.push([result.applied, update.suggestedBy ?? null]);
        }
      } catch (reason) {
        const message = toMessage(reason);
        if (joinedDocument.settled) dropDocument(id, message);
        else markOutcomeUnknown(id, message);
        setDetail(message);
        onNotice(i18n._(msg`This document drifted while live editing started, so Lattice stopped joining it. Syncing will reconcile it.`));
        return true;
      }
    }
    if (usedFullJoin) forceFullJoinDocIds.current.delete(id);
    publishLivePaths();
    docId.current = id;
    publishUnacknowledged();
    setOpenDoc({ id, comments: joined.comments ?? [], changes: joined.changes ?? [] });
    for (const [applied, by] of bufferedApplied) shiftAnchors(id, applied, by);
    setDetail(null);
    const resumed = (held && joined.resumed) || resumedLeft;
    const { base, ...how } = joinDelivery(text, {
      replacedText, heldShared, agreed: resumed ? null : joined.agreed ?? null,
      local: resumed && joinedDocument ? proofOf(joinedDocument).localCopy(joinedDocument) : null,
    });
    deliverRemoteText(id, text, base, how);
    return true;
  }).catch((reason) => {
    if (!isCancelled() && sameConnection()) setDetail(String(reason));
    return true;
  }).finally(() => {
    const set = joining.current.get(id);
    if (set) {
      set.delete(joinTask);
      if (set.size === 0) joining.current.delete(id);
    }
  });
  let set = joining.current.get(id);
  if (!set) {
    set = new Set();
    joining.current.set(id, set);
  }
  set.add(joinTask);
  void pathsByDocId;
}
