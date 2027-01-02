/**
 * Live editing against Overleaf for the file currently open.
 *
 * This owns the connection, the map from project paths to Overleaf document
 * ids, and the per-document state machine. Local edits leave as operations a
 * moment after they are typed; a collaborator's arrive as operations and are
 * applied to the buffer, which keeps the caret and the place with their text.
 *
 * It is deliberately failure-tolerant: anything unexpected — a rejected
 * update, a document that drifted, a dropped connection — stops the live
 * channel and leaves the existing sync to keep the project correct. A live
 * channel is an improvement on syncing, never a replacement for it.
 */
import { useCallback, useEffect, useLayoutEffect, useReducer, useRef } from "react";
import { msg } from "@lingui/core/macro";
import { useLingui } from "@lingui/react/macro";
import { invoke } from "@tauri-apps/api/core";
import { toMessage } from "../app-utils";
import { useStoreSlice } from "../hooks/use-store-slice";
import { i18n } from "../i18n";
import { hostErrorText } from "../platform/host-error-text";
import { OtDocument, preciseOps, type OtOp } from "./ot";
import { channelFields, projectAccess } from "./overleaf-connection-store";
import { DocumentProofs } from "./overleaf-document-proof";
import { startRealtimeDocJoin } from "./overleaf-realtime-join";
import {
  pauseRealtimePaths, reconcileUnknownDoc,
  type PendingCancelLeave, type RealtimeLifecycleRefs,
} from "./overleaf-realtime-lifecycle";
import { onOverleafEvent } from "./overleaf-realtime-listen";
import { useOverleafRealtimeConnection } from "./use-overleaf-realtime-connection";
import { useOpenDocReview } from "./use-open-doc-review";
import { useOverleafDocumentTree } from "./use-overleaf-document-tree";
import {
  driftNotice, isOwnUpdate, overleafDocHash, replacedNotice, unconfirmedNotice,
  type CommentRange, type DocUpdateEvent, type OverleafCommentTarget,
  type OverleafRealtimeOptions, type OverleafRemoteTextContext, type ReservedOperation, type TrackedChange,
} from "./overleaf-realtime-model";

export type { OverleafCommentTarget, OverleafRemoteTextContext, ReservedOperation, TrackedChange };

/** Shared empty arrays, so "none" is a stable reference across renders. */
const EMPTY_COMMENTS: CommentRange[] = [];
const EMPTY_CHANGES: TrackedChange[] = [];
/** How long a document that will not settle is allowed to hold the channel. */
const DRAIN_TIMEOUT_MS = 15_000;
/** At most this often per document, an update carries the hash of the text it produces. */
const HASH_INTERVAL_MS = 5_000;
/**
 * Typing is coalesced into one operation for at most this long, counted from
 * the first keystroke not yet sent — never pushed back by the ones after it,
 * or someone typing without a pause would send nothing until they stopped.
 */
const SEND_INTERVAL_MS = 250;

export function useOverleafRealtime(options: OverleafRealtimeOptions) {
  // For rendered text and caller-initiated actions only. `t` changes identity
  // with the interface language, so anything the connection or open-document
  // effects depend on translates through `i18n._(msg…)` instead: a dependency
  // on `t` turns a language change into a disconnect and a failed handoff.
  const { t } = useLingui();
  const { store } = options;
  const { status, detail, liveFile, unacknowledged, projectPermission } = useStoreSlice(store, channelFields);
  const { setStatus, setDetail, setLiveFile, setUnacknowledged } = store.getState();
  // Bumped to re-join the open document, which is how the suggestion list is
  // re-read: accepting one is an endpoint, not an operation, so nothing on the
  // channel would otherwise tell us the ranges moved.
  const [reloadNonce, bumpReloadNonce] = useReducer(increment, 0);
  // Stays true across transient remote-text write IPC calls so keystrokes
  // typed while applying a co-author update remain in lockstep.
  const [docSynced, setDocSynced] = useReducer((_: boolean, next: boolean) => next, false);

  const publicId = useRef<string | null>(null);
  const suspendedPaths = useRef(new Set<string>());
  useEffect(() => () => suspendedPaths.current.clear(), [options.projectRoot]);
  const isHeldOrSuspended = (path: string) => (
    suspendedPaths.current.has(path) || Boolean(callbacks.current.heldPaths?.current.has(path))
  );
  /**
   * Every document this connection is holding, not only the one on screen: a
   * document that still owes the server an operation stays after the writer
   * moves on, because the answer is addressed to it. Thrown away at the
   * switch, the last edit made in it would go too.
   */
  const documents = useRef<Map<string, OtDocument>>(new Map());
  const joining = useRef(new Map<string, Set<Promise<boolean>>>());
  const pendingCancelLeaves = useRef(new Map<string, PendingCancelLeave>());
  const { docs, entities, livePaths, pathsByDocId, publishLivePaths, noteDocumentTree } = useOverleafDocumentTree(
    documents,
    store,
    joining,
    pendingCancelLeaves,
  );
  /** Updates received after joining a room but before its snapshot reaches React. */
  const joiningUpdates = useRef<Map<string, DocUpdateEvent[]>>(new Map());
  /** Documents kept alive only until they settle, then left. */
  const draining = useRef<Map<string, ReturnType<typeof setTimeout>>>(new Map());
  /**
   * A send whose outcome could not be proven. These documents remain owned by
   * OT — and therefore excluded from ordinary sync — until a late ack or
   * catch-up proves what happened.
   */
  const uncertain = useRef<Set<string>>(new Set());
  const reconciling = useRef(new Map<string, object>());
  /** The one being edited: local typing goes here, and it drives the editor. */
  const docId = useRef<string | null>(null);
  const sendTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  /** Typed but not yet sent (see `SEND_INTERVAL_MS`), so not yet in the document. */
  const unsentText = useRef<string | null>(null);
  /** Set by `reload` / `resumePaths({ forceFullJoin: true })`: take the server's copy instead of resuming for these doc ids. */
  const forceFullJoinDocIds = useRef(new Set<string>());
  const pendingResumePaths = useRef(new Set<string>());
  /** Copies missing an operation sent outside them (a reject's inverse): nothing is sent or applied until a full join. */
  const resyncing = useRef(new Set<string>());
  const flushRef = useRef<(id: string | null, send: { version: number; ops: OtOp[]; tracked?: boolean } | null, dupIfSource?: readonly string[]) => Promise<void>>(async () => undefined);
  const reconcileUnknownRef = useRef<(id: string) => void>(() => undefined);
  const sendTypingRef = useRef<(id: string) => void>(() => undefined);
  const requestReconnectRef = useRef<(reason: string, immediate?: boolean) => void>(() => undefined);
  /** The root that owns every document currently held by this hook. */
  const connectionRoot = useRef<string | null>(null);
  const remoteDeliveries = useRef(new WeakMap<OtDocument, { tail: Promise<void>; pending: number }>());
  const proofs = useRef(new DocumentProofs());
  const proofOf = (doc: OtDocument) => proofs.current.of(doc);
  const leaving = useRef(new Map<string, Promise<boolean>>());
  /** Connections lost, counted once their documents are released; see `release`. */
  const drops = useRef(0);
  /** Bumped on every teardown/disconnect so A1→B→A2 settlements cannot touch A2. */
  const connectionEpoch = useRef(0);
  const documentEpoch = useRef(0);
  /** When each document last sent a hash; see `HASH_INTERVAL_MS`. */
  const lastHashed = useRef(new WeakMap<OtDocument, number>());
  /** Said once per session: see `asOverleafStores` in ./ot. */
  const toldAboutReplacement = useRef(false);
  const noteReplaced = () => {
    if (toldAboutReplacement.current) return;
    toldAboutReplacement.current = true;
    callbacks.current.onNotice(replacedNotice());
  };

  const { permission, canWrite } = projectAccess(projectPermission, options.projectRoot);
  // Read through refs inside the event listener so it can stay mounted for the
  // whole session instead of being torn down on every keystroke.
  const callbacks = useRef(options);
  const canContribute = useRef(canWrite);
  useLayoutEffect(() => {
    callbacks.current = options;
    canContribute.current = canWrite;
  });

  /** Whether `source` is us: this connection, or an earlier one that carried `doc`'s unanswered operation. */
  const isMine = (source: string | null, doc?: OtDocument) => isOwnUpdate(source, publicId.current, doc?.submittedVia);
  /**
   * After a replay on a new connection, send the still-unanswered operation
   * again, naming every connection it went out on before. If one of those
   * already landed it, Overleaf acknowledges the resend instead of applying it
   * twice; if none did, this is the operation finally arriving. This is what
   * Overleaf's own editor does on reconnect. On the connection that already
   * carried it, nothing is resent: a missing answer there may still come.
   */
  const resendAfterReplay = (id: string, doc: OtDocument) => {
    const current = publicId.current;
    const earlier = doc.submittedVia;
    if (!current || !doc.waiting || !earlier.length || earlier.includes(current)) return;
    const send = doc.resend();
    if (send) void flushRef.current(id, send, send.dupIfSource);
  };
  const deliveryPending = (doc: OtDocument | null | undefined) => Boolean(doc && remoteDeliveries.current.get(doc)?.pending);
  const openDocument = () => (docId.current ? documents.current.get(docId.current) : undefined);
  /** Typing not yet sent has not entered OtDocument yet, but it is still local work. */
  const typingUnsent = () => sendTimer.current !== null || unsentText.current !== null;
  /** Re-join a `resyncing` doc once nothing of ours is outstanding: after an ack, a settling replay, a delivery. */
  const resyncIfDue = useCallback((id: string) => {
    const doc = documents.current.get(id);
    if (!resyncing.current.has(id) || docId.current !== id || !doc?.settled || deliveryPending(doc) || uncertain.current.has(id)) return;
    bumpReloadNonce();
  }, []);
  const {
    openDoc, setOpenDoc, patchOpenDoc, shiftAnchors, onReviewEvent, noteProject, resetProject, suggester,
    capability, remoteTrackChanges, setLocalOptIn,
  } = useOpenDocReview((id) => {
    const doc = documents.current.get(id);
    const projectRoot = connectionRoot.current;
    return doc && projectRoot && docId.current === id && doc.settled && !typingUnsent() && !deliveryPending(doc)
      && !uncertain.current.has(id) && !leaving.current.has(id) && !resyncing.current.has(id) ? { doc, projectRoot } : null;
  });
  const clearSendTimer = () => {
    if (sendTimer.current) clearTimeout(sendTimer.current);
    sendTimer.current = null;
  };
  /**
   * Say whether the open document holds local work Overleaf has not
   * acknowledged: typing not yet sent, an operation on the wire or queued
   * behind one, or a send of unknown outcome. The save slot says "Synced"
   * only once this is false. Called wherever one of those changes: they
   * live in refs and OtDocument, which React does not watch.
   */
  const publishUnacknowledged = useCallback(() => {
    const id = docId.current;
    const doc = id ? documents.current.get(id) : undefined;
    setUnacknowledged(Boolean(id && doc && (typingUnsent() || !doc.settled || uncertain.current.has(id) || resyncing.current.has(id))));
  }, [setUnacknowledged]);
  const cancelDrain = (id: string) => {
    clearTimeout(draining.current.get(id));
    draining.current.delete(id);
  };

  /** Let go of a document for good: leave the room and forget it. */
  const release = useCallback((id: string) => {
    if (leaving.current.has(id)) return;
    const doc = documents.current.get(id);
    const projectRoot = connectionRoot.current;
    if (!doc || !projectRoot) return;
    cancelDrain(id);
    const proof = proofOf(doc);
    const releaseReceipt = proof.receipt;
    const checkpoint = proof.checkpoint(doc);
    const drop = drops.current;
    const held = () => connectionRoot.current === projectRoot && documents.current.get(id) === doc;
    // Rust checkpoints under the sync lease before leaving. Keep frontend
    // ownership too until IPC succeeds; a failed write must not enable REST.
    // Unless a drop closed its rooms: a settled document owes nothing, and
    // held, no sync would take it. A project switch closes them too, and
    // this hook then holds nothing: no pause to report.
    const pending = invoke("overleaf_rt_leave_doc", {
      projectRoot, docId: id, receipt: releaseReceipt, checkpoint,
    }).then(() => "checkpointed" as const, (reason) => {
      if (held() && proofOf(doc).receipt !== releaseReceipt) return "replaced" as const;
      if (drops.current !== drop && doc.settled) return "released" as const;
      const detail = String(reason);
      if (held()) callbacks.current.onNotice(i18n._(msg`Could not hand this file back to Overleaf sync (${detail}). Syncing remains paused for this file.`));
      return null;
    }).then((outcome) => {
      if (!outcome) return false;
      if (!held()) return true;
      if (proofOf(doc).receipt !== releaseReceipt) return true;
      uncertain.current.delete(id);
      reconciling.current.delete(id);
      documents.current.delete(id);
      if (outcome === "checkpointed" && !forceFullJoinDocIds.current.has(id)) {
        proofs.current.park(id, doc, checkpoint);
      }
      publishLivePaths();
      const releasedPath = pathsByDocId.current.get(id);
      if (
        releasedPath
        && pendingResumePaths.current.delete(releasedPath)
        && releasedPath === callbacks.current.activeFile
        && !suspendedPaths.current.has(releasedPath)
        && !callbacks.current.heldPaths?.current.has(releasedPath)
      ) {
        bumpReloadNonce();
      }
      return true;
    }).finally(() => {
      if (leaving.current.get(id) === pending) leaving.current.delete(id);
    });
    leaving.current.set(id, pending);
  }, [pathsByDocId, publishLivePaths]);

  /** Release a document that has settled and is no longer the one being edited (or is draining). */
  const releaseIfDone = useCallback((id: string, doc: OtDocument) => {
    if (doc.settled && (draining.current.has(id) || docId.current !== id)) release(id);
  }, [release]);

  /**
   * Keep an ambiguous send away from ordinary syncing and ask Overleaf to
   * replay what happened. A timeout is not a rejection: the server may have
   * committed the operation before its answer was lost.
   */
  const markOutcomeUnknown = useCallback((id: string, reason: unknown) => {
    const first = !uncertain.current.has(id);
    uncertain.current.add(id);
    publishLivePaths();
    publishUnacknowledged();
    const message = unconfirmedNotice(pathsByDocId.current.get(id), String(reason));
    if (docId.current === id) setDetail(message);
    if (first) callbacks.current.onNotice(message);
    reconcileUnknownRef.current(id);
  }, [pathsByDocId, publishLivePaths, publishUnacknowledged, setDetail]);

  /**
   * Stop editing the open document, without necessarily letting go of it.
   *
   * Typing not yet sent goes in first: cancelling that timer on the way out
   * is how a sentence typed just before clicking another file used to vanish.
   * A document that still owes the server an operation stays in its room
   * until the answer, which is addressed to it, arrives. (Current Overleaf
   * broadcasts to the whole project and treats `leaveDoc` as a no-op, but
   * older deployments still route by document room —
   * docs/overleaf-protocol.md.)
   */
  const stopDocument = useCallback(() => {
    documentEpoch.current += 1;
    clearSendTimer();
    const previous = docId.current;
    const prevPath = previous ? pathsByDocId.current.get(previous) : undefined;
    const typed = unsentText.current;
    unsentText.current = null;
    docId.current = null;
    setLiveFile(false);
    setDocSynced(false);
    setOpenDoc(null);
    if (prevPath) callbacks.current.onLeaveLive?.([prevPath]);
    publishUnacknowledged();
    const doc = previous ? documents.current.get(previous) : undefined;
    if (!previous || !doc) return;

    if (typed !== null && canContribute.current) {
      // Snapshot tracked flag synchronously before flushing/queueing.
      const tracked = suggester() !== null;
      const { send, replaced } = proofOf(doc).typed(doc, typed, tracked);
      if (replaced) noteReplaced();
      void flushRef.current(previous, send);
    }
    if (doc.settled) {
      release(previous);
      return;
    }
    // Held until the server answers, and no longer: a document that will never
    // settle — the connection died mid-operation — must not keep its room for
    // the rest of the session.
    draining.current.set(previous, setTimeout(() => {
      const held = documents.current.get(previous);
      if (!held || held.settled) release(previous);
      else markOutcomeUnknown(previous, i18n._(msg`the acknowledgement did not arrive in time`));
    }, DRAIN_TIMEOUT_MS));
  }, [markOutcomeUnknown, pathsByDocId, publishUnacknowledged, release, setLiveFile, setOpenDoc, suggester]);

  /** Every document goes, on the way to shutting the connection down. */
  const stopEverything = useCallback(() => {
    connectionEpoch.current += 1;
    stopDocument();
    for (const id of [...documents.current.keys()]) release(id);
    // Intentional project teardown has no remaining frontend sync owner.
    documents.current.clear();
    proofs.current.unpark();
    leaving.current.clear();
    joining.current.clear();
    reconciling.current.clear();
    pendingCancelLeaves.current.clear();
    resyncing.current.clear();
    pendingResumePaths.current.clear();
    forceFullJoinDocIds.current.clear();
    publishLivePaths();
  }, [publishLivePaths, release, stopDocument]);

  /** Pause live OT for `paths` without queuing an ordinary REST sync. Returns `false` if any leave failed or remains owned/joining. */
  const pausePaths = useCallback(
    (paths: readonly string[]): Promise<boolean> => pauseRealtimePaths(
      paths,
      callbacks.current.projectRoot,
      callbacks.current.activeFile,
      {
        connectionRoot, drops, connectionEpoch, documents, joining, leaving,
        pendingCancelLeaves, pendingResumePaths, suspendedPaths, unsentText, pathsByDocId,
        onLeaveLive: (left) => callbacks.current.onLeaveLive?.(left),
        onNotice: (message) => callbacks.current.onNotice(message),
        publishLivePaths, stopDocument, bumpReloadNonce, release,
      },
    ),
    [pathsByDocId, publishLivePaths, release, stopDocument],
  );

  /** Unpark and require a full server join for every doc matching `paths` on next open/resume. */
  const invalidateParkedProofs = useCallback((paths: readonly string[]) => {
    if (!paths.length) return;
    const targetSet = new Set(paths);
    for (const [id, docPath] of pathsByDocId.current.entries()) {
      if (!targetSet.has(docPath)) continue;
      proofs.current.unpark(id);
      forceFullJoinDocIds.current.add(id);
    }
  }, [pathsByDocId]);

  /** Hand disk edits to ordinary sync without discarding unacknowledged OT. */
  const suspendPaths = useCallback((paths: readonly string[]) => {
    const { projectRoot, activeFile } = callbacks.current;
    if (!projectRoot || !paths.length) return;
    const targetSet = new Set(paths);
    for (const path of paths) {
      pendingResumePaths.current.delete(path);
      suspendedPaths.current.add(path);
    }
    callbacks.current.onLeaveLive?.(paths);
    if (activeFile && targetSet.has(activeFile)) {
      // The buffer and disk no longer share OT's base. Preserve the buffer for
      // save's three-way merge; only already-owned operations may still drain.
      unsentText.current = null;
      stopDocument();
      bumpReloadNonce();
    }
    callbacks.current.onNeedsSync?.(paths);
  }, [stopDocument]);

  /** Rejoin only files whose ordinary sync completed and whose OT has drained. */
  const resumePaths = useCallback((paths: readonly string[], options?: { forceFullJoin?: boolean }) => {
    const { projectRoot, activeFile } = callbacks.current;
    if (!projectRoot) return;
    for (const path of paths) {
      if (callbacks.current.heldPaths?.current.has(path)) continue;
      const unsettledOwner = [...documents.current.entries()].some(
        ([id, doc]) => pathsByDocId.current.get(id) === path && (!doc.settled || !leaving.current.has(id)),
      );
      if (unsettledOwner) continue;
      const leavingSettled = [...documents.current.entries()].some(
        ([id, doc]) => pathsByDocId.current.get(id) === path && doc.settled && leaving.current.has(id),
      );
      if (!suspendedPaths.current.delete(path)) continue;
      if (options?.forceFullJoin) {
        for (const [id, docPath] of pathsByDocId.current.entries()) {
          if (docPath !== path) continue;
          proofs.current.unpark(id);
          forceFullJoinDocIds.current.add(id);
        }
      }
      if (leavingSettled) {
        pendingResumePaths.current.add(path);
      } else if (path === activeFile) {
        bumpReloadNonce();
      }
    }
  }, [pathsByDocId]);

  /** True when `path` still owns an unsettled OT operation, unsent typing, or pending remote delivery. */
  const hasInFlightOp = useCallback((path: string) => {
    if (docId.current && pathsByDocId.current.get(docId.current) === path && unsentText.current !== null) {
      const openDoc = documents.current.get(docId.current);
      if (openDoc && unsentText.current !== openDoc.text) return true;
    }
    for (const [id, doc] of documents.current.entries()) {
      if (pathsByDocId.current.get(id) === path && (!doc.settled || deliveryPending(doc))) {
        return true;
      }
    }
    return false;
  }, [pathsByDocId]);

  /**
   * A broken connection is different from an intentional shutdown: settled
   * documents can go, but any unacknowledged one has an unknown remote outcome
   * and must keep blocking ordinary sync.
   */
  const stopAfterDisconnect = useCallback((reason: string) => {
    const livePathsNow = [...documents.current.keys()]
      .map((id) => pathsByDocId.current.get(id))
      .filter((p): p is string => Boolean(p));
    if (livePathsNow.length) callbacks.current.onLeaveLive?.(livePathsNow);
    stopDocument();
    for (const [id, doc] of [...documents.current.entries()]) {
      if (doc.settled) release(id);
      else markOutcomeUnknown(id, reason);
    }
    drops.current += 1;
    connectionEpoch.current += 1;
    reconciling.current.clear();
  }, [markOutcomeUnknown, pathsByDocId, release, stopDocument]);

  const fail = useCallback((message: string, projectRoot = connectionRoot.current) => {
    if (!projectRoot || connectionRoot.current !== projectRoot) return;
    stopAfterDisconnect(message);
    setStatus("error");
    setDetail(message);
    // Disconnecting on purpose emits no `disconnected` event, so ask for the
    // reconnect here; otherwise one rejection ends live editing for the session.
    void invoke("overleaf_rt_disconnect", { projectRoot }).catch(() => {}).finally(() => {
      if (connectionRoot.current === projectRoot) requestReconnectRef.current(message);
    });
  }, [setDetail, setStatus, stopAfterDisconnect]);

  /**
   * Give up on one document without giving up the connection: one file
   * failing says nothing about the others, or about chat, presence and the
   * file tree riding the same socket. This file falls back to syncing.
   */
  const dropDocument = useCallback((id: string, message: string) => {
    if (docId.current === id) {
      const path = pathsByDocId.current.get(id);
      clearSendTimer();
      unsentText.current = null;
      docId.current = null;
      setLiveFile(false);
      setDocSynced(false);
      setOpenDoc(null);
      setDetail(message);
      if (path) callbacks.current.onLeaveLive?.([path]);
      publishUnacknowledged();
    }
    release(id);
  }, [pathsByDocId, publishUnacknowledged, release, setDetail, setLiveFile, setOpenDoc]);

  // OT advances synchronously, but checking/writing the disk crosses IPC. Keep
  // deliveries ordered and never send an intermediate editor snapshot back
  // over a newer remote operation. Typing in the meantime is carried onto the
  // new text (see OverleafRemoteTextContext) and sent once the delivery is
  // through. A disagreement hands the file back to the ordinary three-way
  // synchronizer, retaining any unacknowledged OT lease.
  const deliverRemoteText = useCallback((
    id: string, text: string, baseContent: string,
    { ops = preciseOps(baseContent, text), carryTyping = false }: { ops?: OtOp[]; carryTyping?: boolean } = {},
  ) => {
    const doc = documents.current.get(id);
    const projectRoot = connectionRoot.current;
    const path = pathsByDocId.current.get(id);
    if (!doc || !projectRoot || !path) return;
    const epoch = documentEpoch.current;
    const isCurrent = () => connectionRoot.current === projectRoot
      && documentEpoch.current === epoch
      && documents.current.get(id) === doc && docId.current === id
      && callbacks.current.projectRoot === projectRoot && callbacks.current.activeFile === path;
    if (!isCurrent()) return;
    // Unsent typing built on the old text must not go out over the new one;
    // the buffer still holds it, and it is sent again from there afterwards.
    clearSendTimer();
    unsentText.current = null;
    setLiveFile(false);
    let queue = remoteDeliveries.current.get(doc);
    if (!queue) remoteDeliveries.current.set(doc, queue = { tail: Promise.resolve(), pending: 0 });
    const delivery = queue;
    delivery.pending += 1;
    const proof = proofOf(doc);
    const mark = proof.deliveryMark();
    const preserveLocal = () => {
      if (!isCurrent()) return;
      // Do not publish stale unsent typing as a new replacement operation.
      // stopDocument drains only operations already owned by OT.
      suspendPaths([path]);
      const message = i18n._(msg`This file changed outside live editing. Local work was kept; regular Overleaf sync will reconcile it.`);
      setDetail(message);
      if (!callbacks.current.onNeedsSync) callbacks.current.onNotice(message);
    };
    delivery.tail = delivery.tail.then(async () => {
      if (!isCurrent()) return;
      try {
        const accepted = await callbacks.current.onRemoteText(text, { projectRoot, path, baseContent, ops, carryTyping, isCurrent });
        if (accepted === true || (accepted !== false && isCurrent())) {
          proof.delivered(mark);
          return;
        }
        // Refused, or the writer moved on while it crossed IPC, perhaps after
        // the disk took it: what the local copy holds is unknown until a delivery lands.
        proof.lost(doc);
        if (accepted === false) preserveLocal();
      } catch {
        proof.lost(doc);
        preserveLocal();
      }
    }).finally(() => {
      delivery.pending -= 1;
      if (!delivery.pending && isCurrent()) {
        setLiveFile(true);
        setDocSynced(true);
      }
      resyncIfDue(id);
    });
  }, [pathsByDocId, resyncIfDue, setDetail, setLiveFile, suspendPaths]);

  /**
   * Ask the server to replay from the last version we trust after a send's
   * acknowledgement went missing.
   *
   * If our update is in the replay, `catchUp` treats it as the missing ack. If
   * it is not, the outcome remains unknown: a late server apply is still
   * possible, so the document stays held rather than being handed to REST.
   */
  const reconcileUnknown = useCallback((id: string): Promise<boolean> => {
    const refs: RealtimeLifecycleRefs = {
      connectionRoot, drops, connectionEpoch, publicId, docId, documents, joining, leaving,
      reconciling, uncertain, resyncing, pendingCancelLeaves, pendingResumePaths, suspendedPaths,
      unsentText, pathsByDocId, proofOf,
      onNotice: (message) => callbacks.current.onNotice(message),
      onLeaveLive: (left) => callbacks.current.onLeaveLive?.(left),
      publishLivePaths, publishUnacknowledged, stopDocument, bumpReloadNonce, release,
      releaseIfDone, resyncIfDue, setDetail, patchOpenDoc, deliverRemoteText, shiftAnchors,
      flush: (doc, send) => flushRef.current(doc, send),
      resendAfterReplay,
    };
    return reconcileUnknownDoc(id, refs);
  }, [deliverRemoteText, patchOpenDoc, pathsByDocId, publishLivePaths, publishUnacknowledged, release, releaseIfDone, resyncIfDue, setDetail, shiftAnchors, stopDocument]);
  useEffect(() => {
    reconcileUnknownRef.current = (id) => void reconcileUnknown(id);
  }, [reconcileUnknown]);

  /** Send whatever a document says is ready, if anything. */
  const flush = useCallback(async (
    id: string | null, send: { version: number; ops: OtOp[]; tracked?: boolean } | null, dupIfSource: readonly string[] = [],
  ) => {
    if (!send || !id) return;
    const projectRoot = connectionRoot.current;
    if (!projectRoot) {
      markOutcomeUnknown(id, i18n._(msg`the Overleaf project connection is no longer active`));
      return;
    }
    // Snapshot `tracked` synchronously before `await overleafDocHash` so a
    // concurrent toggle cannot reclassify ops typed before the toggle.
    const tracked = send.tracked ?? (suggester() !== null);
    const doc = documents.current.get(id);
    // Recorded before the send can fail: an operation whose answer is lost
    // with its connection must still be recognised as ours when it is
    // replayed under this id after a reconnect.
    doc?.noteSubmitted(publicId.current);
    // Now and then, say what the document should read once this lands:
    // Overleaf rejects the update when its copy disagrees, so drift fails
    // loudly and falls back to syncing. Not on every keystroke, like
    // Overleaf's own editor: hashing the whole document costs.
    const sentText = doc && doc.version === send.version ? doc.sentText : null;
    const now = Date.now();
    const hashDue = sentText !== null && now - (lastHashed.current.get(doc!) ?? -Infinity) >= HASH_INTERVAL_MS;
    if (hashDue) lastHashed.current.set(doc!, now);
    try {
      const hash = hashDue ? await overleafDocHash(sentText) : null;
      await invoke("overleaf_rt_send_ops", {
        projectRoot, docId: id, version: send.version, ops: send.ops, tracked,
        ...(dupIfSource.length ? { dupIfSource } : {}), ...(hash ? { hash } : {}),
      });
    } catch (reason) {
      // A rejected Promise only says the acknowledgement did not reach this
      // call. The server may already have committed the operation, so handing
      // the file to REST (or blindly sending the op again) could duplicate or
      // overwrite it. Keep ownership and reconcile by replaying history.
      if (connectionRoot.current === projectRoot) markOutcomeUnknown(id, reason);
    }
  }, [markOutcomeUnknown, suggester]);
  useEffect(() => {
    flushRef.current = flush;
  }, [flush]);

  // ---- events -------------------------------------------------------------
  // Registered before anything connects, so nothing the backend emits during
  // the join can be missed. Only the project this hook is connecting is heard:
  // a disconnect queued by the previous project must not tear down, or
  // reconnect, the next one's channel.

  useEffect(() => onOverleafEvent(() => (callbacks.current.enabled ? callbacks.current.projectRoot : null), (payload) => {
    if (onReviewEvent(payload)) return;
    switch (payload.type) {
      case "connected":
        publicId.current = payload.publicId;
        for (const id of uncertain.current) reconcileUnknownRef.current(id);
        return;
      case "projectJoined":
      case "treeChanged":
        // Somebody created, renamed, moved or deleted something; a file that
        // appeared this way is joinable straight away. A permission is never
        // taken from these events, only from the connect result: each
        // handshake must name the role for the connection it set up.
        noteDocumentTree(payload.docs, payload.type === "treeChanged" ? payload.entities : undefined);
        return;
      case "disconnected": {
        const reason = payload.reason || i18n._(msg`The realtime connection closed.`);
        stopAfterDisconnect(reason);
        requestReconnectRef.current(reason);
        return;
      }
      case "otError": {
        // Overleaf addresses a rejection to the document it happened in, and
        // one document failing says nothing about the others.
        if (payload.docId && !documents.current.has(payload.docId)) return;
        const detail = payload.message;
        if (payload.docId) dropDocument(payload.docId, i18n._(msg`Overleaf rejected a live update (${detail}).`));
        else fail(detail);
        callbacks.current.onNotice(i18n._(msg`Overleaf rejected a live update (${detail}). Falling back to syncing.`));
        return;
      }
      case "docAck": {
        // Overleaf never sends an operation back to whoever sent it: the
        // originating client gets the version alone, and that is the
        // acknowledgement. Answers arrive for a document being drained too,
        // and that is the point of keeping it.
        const doc = documents.current.get(payload.docId);
        if (!doc) return;
        try {
          const wasUncertain = uncertain.current.delete(payload.docId);
          publishLivePaths();
          void flush(payload.docId, doc.acknowledge(payload.version).send);
          if (wasUncertain && docId.current === payload.docId) setDetail(null);
          publishUnacknowledged();
          releaseIfDone(payload.docId, doc);
          resyncIfDue(payload.docId);
        } catch (reason) {
          dropDocument(payload.docId, toMessage(reason));
          callbacks.current.onNotice(driftNotice());
        }
        return;
      }
      case "docUpdate": {
        const doc = documents.current.get(payload.docId);
        if (!doc) {
          joiningUpdates.current.get(payload.docId)?.push(payload);
          return;
        }
        // Our own work coming back is already in this copy; only the separate
        // acknowledgement moves the state machine on.
        if (isMine(payload.source, doc)) return;
        // After a reject's answer, updates build on text this copy lacks.
        if (resyncing.current.has(payload.docId) && doc.settled) return;
        try {
          const onScreen = payload.docId === docId.current;
          // Typing not yet sent goes into the document first, so the update is
          // transformed against it like any other local work, and the buffer
          // still holds exactly what the document was made from.
          if (onScreen) sendTypingRef.current(payload.docId);
          const baseContent = doc.text;
          const { text, applied } = proofOf(doc).remote(doc, payload.ops, payload.version);
          shiftAnchors(payload.docId, applied, payload.suggestedBy ?? null);
          // A document being drained still has to apply this, or its own
          // outstanding operation is transformed against the wrong history.
          // Nobody is looking at it, so nothing is drawn.
          if (onScreen) deliverRemoteText(payload.docId, text, baseContent, { ops: applied, carryTyping: true });
        } catch (reason) {
          dropDocument(payload.docId, toMessage(reason));
          callbacks.current.onNotice(driftNotice());
        }
      }
    }
  }), [
    deliverRemoteText, dropDocument, fail, flush, noteDocumentTree, onReviewEvent, publishLivePaths, publishUnacknowledged,
    releaseIfDone, resyncIfDue, setDetail, shiftAnchors, stopAfterDisconnect,
  ]);

  // ---- connection ---------------------------------------------------------

  useOverleafRealtimeConnection({
    store, enabled: options.enabled, projectRoot: options.projectRoot, projectPermission, callbacksRef: callbacks,
    publicIdRef: publicId, connectionRootRef: connectionRoot, uncertainRef: uncertain, reconcileUnknownRef, requestReconnectRef,
    noteDocumentTree, noteProject, resetProject, stopEverything,
  });

  // ---- the open file ------------------------------------------------------

  // Resolved here rather than inside the effect so the effect can depend on
  // the document id itself. `docs` is replaced wholesale every time anyone in
  // the project creates, renames, moves or deletes anything, and depending on
  // the map meant an unrelated file appearing would leave and re-join the
  // document being typed in — replacing the buffer with the server's copy and
  // taking every keystroke not yet acknowledged with it.
  const activeDocId = options.activeFile ? docs.get(options.activeFile) ?? null : null;

  useEffect(() => {
    const id = activeDocId;
    const wasOpen = id !== null && docId.current === id;
    stopDocument();
    // Only text documents Overleaf tracks can be edited live; anything else
    // (figures, files added since we joined) keeps going through syncing.
    if (!options.documents || status !== "live" || !options.activeFile || !id) return;
    if (isHeldOrSuspended(options.activeFile)) {
      return;
    }
    const activeFile = options.activeFile;
    let cancelled = false;
    const pendingUpdates: DocUpdateEvent[] = [];
    const pendingByDocument = joiningUpdates.current;
    pendingByDocument.set(id, pendingUpdates);
    // Coming back to a document that was still draining: it is being edited
    // again, so the timer that would have given up its room has to go, or it
    // would fire in the middle of typing.
    cancelDrain(id);
    startRealtimeDocJoin({
      id, activeFile, wasOpen,
      isCancelled: () => cancelled,
      isHeldOrSuspended,
      pendingUpdates, pendingByDocument,
      connectionRoot, drops, connectionEpoch, publicId, docId, documents, joining, leaving,
      pendingCancelLeaves, forceFullJoinDocIds, resyncing, uncertain, proofs, pathsByDocId,
      onNotice: (message) => callbacks.current.onNotice(message),
      setDetail, publishLivePaths, publishUnacknowledged, markOutcomeUnknown,
      dropDocument, flush, resendAfterReplay, setOpenDoc, shiftAnchors, deliverRemoteText,
    });
    return () => {
      cancelled = true;
      if (pendingByDocument.get(id) === pendingUpdates) pendingByDocument.delete(id);
    };
  }, [
    options.activeFile, options.documents, options.projectRoot, activeDocId, status, reloadNonce,
    deliverRemoteText, stopDocument, flush, dropDocument, markOutcomeUnknown, publishLivePaths, publishUnacknowledged, setOpenDoc, shiftAnchors,
    setDetail, pathsByDocId,
  ]);

  // ---- local edits and out-of-band operations -------------------------------

  /** Put the typing not yet sent into document `id`, which goes out now unless an earlier operation is still unanswered. */
  const sendTyping = useCallback((id: string) => {
    clearSendTimer();
    const text = unsentText.current;
    unsentText.current = null;
    // Read again rather than closing over it: the writer may have moved to
    // another file in the meantime, and this text belongs to the old one.
    const current = docId.current === id ? documents.current.get(id) : null;
    const path = pathsByDocId.current.get(id);
    if (text === null || !current || (path && isHeldOrSuspended(path))) {
      if (text !== null) publishUnacknowledged();
      return;
    }
    const by = suggester();
    const { send, replaced, ops } = proofOf(current).typed(current, text, by !== null);
    // Queued behind an answer or not, the text has moved: so have anchors.
    shiftAnchors(id, ops, by);
    // Typing that changed nothing settles here; anything else waits on its ack.
    publishUnacknowledged();
    void flush(id, send);
    if (replaced) {
      // Overleaf stores these characters as U+FFFD, and so does the
      // document now; the editor has to show the same, or the two copies
      // disagree without anyone being told.
      noteReplaced();
      deliverRemoteText(id, current.text, text, { carryTyping: true });
    }
  }, [deliverRemoteText, flush, pathsByDocId, publishUnacknowledged, shiftAnchors, suggester]);
  useEffect(() => {
    sendTypingRef.current = sendTyping;
  }, [sendTyping]);

  /** Flush any coalesced unsent typing immediately for the open document. */
  const flushTyping = useCallback(() => {
    if (docId.current && unsentText.current !== null) sendTyping(docId.current);
  }, [sendTyping]);

  /** Feed the editor's current text in; ops go out when it differs. */
  const pushLocal = useCallback((text: string) => {
    const id = docId.current;
    const activePath = callbacks.current.activeFile;
    if (activePath && isHeldOrSuspended(activePath)) return;
    // Resyncing: typing stays in the editor, for the re-join to hand to regular sync.
    if (!id || !documents.current.has(id) || !canContribute.current || deliveryPending(documents.current.get(id)) || resyncing.current.has(id)) return;
    // Coalesce keystrokes: one operation per SEND_INTERVAL_MS keeps the
    // channel quiet without anyone noticing a delay. Held where leaving the
    // document, or a co-author's operation, can find it, because until it is
    // sent this text exists nowhere else on this side of the wire.
    unsentText.current = text;
    if (!sendTimer.current) {
      sendTimer.current = setTimeout(() => {
        sendTimer.current = null;
        sendTyping(id);
      }, SEND_INTERVAL_MS);
    }
    publishUnacknowledged();
  }, [publishUnacknowledged, sendTyping]);

  /**
   * Anchor a new comment thread to a span of the open document. Resolves once
   * Overleaf has it; rejects when the document is not live or an edit is still
   * in flight, which the caller should report rather than swallow.
   */
  const anchorComment = useCallback(async (target: OverleafCommentTarget, threadId: string, position: number, quote: string) => {
    const doc = documents.current.get(target.docId);
    if (
      !doc
      || docId.current !== target.docId
      || connectionRoot.current !== target.projectRoot
      || callbacks.current.activeFile !== target.path
      || deliveryPending(doc)
      || resyncing.current.has(target.docId)
    ) {
      throw new Error(t`The commented file is no longer open live with Overleaf. Try again.`);
    }
    // An anchor is an operation like any other, so it needs the wire to
    // itself; typing while one is outstanding would be built on a version the
    // server has not confirmed.
    const reserved = doc.anchor();
    if (!reserved) throw new Error(t`An edit is still on its way to Overleaf. Try again in a moment.`);
    doc.noteSubmitted(publicId.current);
    publishUnacknowledged();
    try {
      await invoke("overleaf_rt_send_comment", {
        projectRoot: target.projectRoot, docId: target.docId, version: reserved.version, position, quote, threadId,
      });
    } catch (reason) {
      // A lost answer (say a 10 s ack timeout) is an unknown outcome like any
      // other send's: replay it, never fail the connection over it.
      if (documents.current.get(target.docId)?.waiting) markOutcomeUnknown(target.docId, reason);
      throw reason;
    }
    // Show it straight away rather than waiting for the round trip.
    patchOpenDoc(target.docId, (current) => ({ comments: [...current.comments, { threadId, position, quote }] }));
  }, [markOutcomeUnknown, patchOpenDoc, publishUnacknowledged, t]);

  return {
    status,
    detail: options.documents && status === "live" && options.activeFile && !activeDocId
      ? t`Overleaf doesn’t support live editing for this file, so it will use regular sync.`
      // Often a host error verbatim, so shown in the interface language.
      : detail && hostErrorText(detail),
    /** True when the open file is being edited through the live channel. */
    liveFile,
    /** Stays true while a live document applies ongoing remote-text deliveries. */
    docSynced,
    /**
     * True while the open file holds local work Overleaf has not acknowledged
     * (typed, sent, queued, or of unknown outcome): live, but not yet synced.
     */
    unacknowledged,
    /**
     * Every path still owned by the live channel, including a file that is no
     * longer open but is waiting for an acknowledgement. Ordinary syncing must
     * skip all of them: an acknowledgement can arrive after the writer switches
     * tabs, and uploading the same bytes meanwhile would be an out-of-band
     * overwrite.
     */
    livePaths,
    /** Overleaf's id for the open document, when it has one. */
    docId: openDoc?.id ?? null,
    permission,
    canWrite,
    capability,
    remoteTrackChanges,
    setLocalOptIn,
    /** Everything in the project by path, with the id its endpoints take (deleting a file needs it). */
    entities,
    /** Comment anchors in the open document, as Overleaf holds them. */
    comments: openDoc?.comments ?? EMPTY_COMMENTS,
    /** Suggestions in the open document. */
    changes: openDoc?.changes ?? EMPTY_CHANGES,
    /**
     * Take the wire for an operation this hook does not build itself — the
     * inverse operations that reject a suggestion — and answer with the version
     * to send it at. Null when the document is not live or one of our own
     * operations is unacknowledged: the server numbers versions, so a second
     * operation built on an unconfirmed one would apply against the wrong history.
     */
    reserveOperation: (): ReservedOperation | null => {
      const id = docId.current;
      const doc = openDocument();
      // Unsent typing would leave on the copy the reject makes stale.
      if (typingUnsent() || deliveryPending(doc) || (id && resyncing.current.has(id))) return null;
      const anchor = doc?.anchor();
      if (!id || !doc || !anchor) return null;
      doc.noteSubmitted(publicId.current);
      // Rejection sends real inverse text ops outside OtDocument, although
      // its reservation is empty. Keep the checkpoint proven so far but never
      // claim this model is current again until a full reset and guarded delivery.
      proofOf(doc).invalidate(doc);
      resyncing.current.add(id);
      publishUnacknowledged();
      return { docId: id, version: anchor.version };
    },
    /** A reserved operation failed without proving whether the server committed it: reconcile by replay. */
    noteReservedOperationUnknown: (reservation: ReservedOperation, reason: unknown) => {
      if (documents.current.get(reservation.docId)?.waiting) markOutcomeUnknown(reservation.docId, reason);
    },
    /** The server version when the open document has nothing local in flight; unlike `reserveOperation`, keeps the wire free. */
    settledVersion: () => {
      const doc = openDocument();
      // Treating typing not yet sent as settled would let a REST mutation reload
      // the server copy over those keystrokes.
      if (typingUnsent() || deliveryPending(doc) || resyncing.current.has(docId.current ?? "")) return null;
      return doc?.settled ? doc.version : null;
    },
    /** Re-read the open document, after accepting or rejecting a suggestion. */
    reload: useCallback(() => {
      const activePath = callbacks.current.activeFile;
      if (activePath && isHeldOrSuspended(activePath)) return;
      const id = docId.current;
      const doc = id ? documents.current.get(id) : undefined;
      // A reject's re-join is owed; it starts once Overleaf answers.
      if (id && resyncing.current.has(id)) {
        resyncIfDue(id);
        return;
      }
      if (typingUnsent() || (doc && !doc.settled) || deliveryPending(doc)) {
        setDetail(i18n._(msg`A local edit has not settled on Overleaf yet, so this document cannot be reloaded safely.`));
        if (id && uncertain.current.has(id)) reconcileUnknownRef.current(id);
        return;
      }
      // Start over from the server's copy rather than resuming from ours:
      // reload follows a change no operation describes — a suggestion
      // accepted, or rejected by an operation we never applied here — so our
      // copy is exactly what cannot be trusted.
      if (id) forceFullJoinDocIds.current.add(id);
      bumpReloadNonce();
    }, [resyncIfDue, setDetail]),
    /** Force an immediate reconnect attempt on the live channel. */
    reconnect: useCallback(() => {
      requestReconnectRef.current(i18n._(msg`manual refresh`), true);
    }, []),
    pushLocal,
    flushTyping,
    /** Before the window leaves its project (#1208). */
    leaveProject: () => loadLeave().then(({ leaveEveryDocument }) => leaveEveryDocument({ root: connectionRoot, documents, leaving, stopDocument, release })),
    /** Undo leaveProject unless a doc is open. */
    rejoin: () => docId.current ?? bumpReloadNonce(),
    pausePaths,
    suspendPaths,
    resumePaths,
    invalidateParkedProofs,
    hasInFlightOp,
    anchorComment,
  };
}

const increment = (count: number) => count + 1;
const loadLeave = () => import("./overleaf-realtime-leave");
