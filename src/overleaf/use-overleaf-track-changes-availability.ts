/**
 * Pre-check state machine and manual/auto Refresh lifecycle for syncing
 * local Track Changes with Overleaf Review (classic Tauri/React app).
 *
 * Mirrors the exact 12-state fail-closed evaluator in GPUI
 * (`overleaf/bridge/review/capability.rs`). Turning sync ON tags only this
 * account's own edits with `meta.tc`; co-author suggestions remain actionable
 * regardless of whether sync is ON or OFF.
 */
import { useCallback, useEffect, useLayoutEffect, useReducer, useRef } from "react";
import { invoke } from "@tauri-apps/api/core";
import { msg } from "@lingui/core/macro";
import { i18n } from "../i18n";
import type { OverleafLink, OverleafStatus } from "../app-types";
import { overleafLinkMatchesSession } from "../app-utils";
import type { OverleafSyncMode } from "../settings/app-settings";
import { onOverleafSessionChanged } from "./overleaf-realtime-listen";
import type { OverleafPermission, TrackChangesCapability } from "./overleaf-realtime-model";

const STALE_CHECK_MS = 15 * 60 * 1000;

export type OverleafTrackChangesAvailability =
  | { kind: "notLinked" }
  | { kind: "gitBridge" }
  | { kind: "syncPaused" }
  | { kind: "signedOut" }
  | { kind: "sessionExpired" }
  | { kind: "hostMismatch"; host: string }
  | { kind: "manualSyncMode" }
  | { kind: "checking" }
  | { kind: "channelOffline"; reason: string }
  | { kind: "readOnly"; reviewer?: boolean }
  | { kind: "planUnsupported" }
  | { kind: "available"; remoteOn: boolean; canAccept: boolean };

export function evaluateTrackChangesAvailability(input: {
  link: (OverleafLink & {
    syncVia?: "rest" | "git";
    permission?: string | null;
    trackChangesCapability?: string | null;
  }) | null;
  status: OverleafStatus | null;
  statusError?: string | null;
  mode: OverleafSyncMode;
  channel: "off" | "connecting" | "live" | "error";
  channelDetail: string | null;
  checking: boolean;
  permission?: OverleafPermission | null;
  capability?: TrackChangesCapability;
  remoteOn?: boolean;
}): OverleafTrackChangesAvailability {
  const { link, status, statusError, mode, channel, channelDetail, checking, permission, capability, remoteOn } = input;
  if (!link) return { kind: "notLinked" };
  if (link.syncVia === "git") return { kind: "gitBridge" };
  if (link.paused) return { kind: "syncPaused" };
  if (statusError) return { kind: "channelOffline", reason: statusError };
  if (!status) return { kind: "checking" };
  if (status.expired) return { kind: "sessionExpired" };
  if (!status.connected) return { kind: "signedOut" };
  if (!overleafLinkMatchesSession(status.host, link.host)) {
    return { kind: "hostMismatch", host: link.host };
  }
  if (mode !== "live") return { kind: "manualSyncMode" };
  if (checking || channel === "connecting") return { kind: "checking" };
  if (channel !== "live") {
    return { kind: "channelOffline", reason: channelDetail ?? i18n._(msg`disconnected`) };
  }
  const effectivePermission = permission != null
    ? permission
    : (link.permission as OverleafPermission | undefined) ?? "unknown";
  if (effectivePermission === "unknown") return { kind: "checking" };
  if (effectivePermission === "readOnly") return { kind: "readOnly" };
  if (effectivePermission === "review") return { kind: "readOnly", reviewer: true };
  const effectiveCap: TrackChangesCapability = capability && capability !== "unknown"
    ? capability
    : (link.trackChangesCapability as TrackChangesCapability | undefined) ?? "unknown";
  if (effectiveCap === "unsupported") return { kind: "planUnsupported" };
  if (effectiveCap === "unknown" && !remoteOn) return { kind: "checking" };
  return {
    kind: "available",
    remoteOn: remoteOn === true,
    canAccept: effectivePermission === "owner" || effectivePermission === "readAndWrite",
  };
}

export function availabilityReason(state: OverleafTrackChangesAvailability): string | null {
  switch (state.kind) {
    case "notLinked":
      return i18n._(msg`Link this project to Overleaf to sync tracked changes.`);
    case "gitBridge":
      return i18n._(msg`Overleaf Review sync isn’t available with Git bridge sync. Switch to Overleaf sync in Settings › Overleaf.`);
    case "syncPaused":
      return i18n._(msg`Overleaf syncing is paused. Resume syncing to use Overleaf Review.`);
    case "signedOut":
      return i18n._(msg`Sign in to Overleaf in Settings › Overleaf to check Track Changes.`);
    case "sessionExpired":
      return i18n._(msg`Your Overleaf session expired. Reconnect in Settings › Overleaf to check Track Changes.`);
    case "hostMismatch":
      return i18n._(msg`Sign in to ${state.host} in Settings › Overleaf to check Track Changes.`);
    case "manualSyncMode":
      return i18n._(msg`Switch Overleaf sync mode to Live sync so tracked changes sync in real time.`);
    case "checking":
      return i18n._(msg`Checking Overleaf Track Changes support…`);
    case "channelOffline":
      return i18n._(msg`Overleaf live channel is offline (${state.reason}). Reconnect or click Refresh.`);
    case "readOnly":
      return state.reviewer
        ? i18n._(msg`Reviewer accounts can’t promote or accept changes in the classic editor. Use Overleaf or the GPUI app to suggest live.`)
        : i18n._(msg`Your Overleaf account has read-only access to this project.`);
    case "planUnsupported":
      return i18n._(msg`Track Changes isn’t available on this Overleaf project (requires a paid or institutional Overleaf plan for the project owner). Local Track Changes still works.`);
    case "available":
      return null;
  }
}

type LinkInput = (OverleafLink & {
  syncVia?: "rest" | "git";
  permission?: string | null;
  syncTrackChanges?: boolean;
  autoMoveAgentEdits?: boolean;
  trackChangesCapability?: string | null;
  trackChangesCheckedAt?: string | null;
}) | null;

type AvailabilityState = {
  checkingKey: string | null;
  probedCap: { key: string; value: TrackChangesCapability | undefined } | null;
  checkedAt: { key: string; source: string | null; value: string | null } | null;
  syncOverride: { key: string; value: boolean; settledLink: LinkInput } | null;
  autoMoveOverride: { key: string; value: boolean; settled: boolean; settledLink: LinkInput } | null;
};

type AvailabilityAction =
  | { type: "reset"; key: string }
  | { type: "dropProbe"; key: string }
  | { type: "startProbe"; key: string }
  | { type: "finishProbe"; key: string; cap?: TrackChangesCapability; checkedAt?: string }
  | { type: "setSyncOverride"; value: AvailabilityState["syncOverride"] }
  | { type: "setAutoMoveOverride"; value: AvailabilityState["autoMoveOverride"] };

const INITIAL_STATE: AvailabilityState = {
  checkingKey: null,
  probedCap: null,
  checkedAt: null,
  syncOverride: null,
  autoMoveOverride: null,
};

function availabilityReducer(state: AvailabilityState, action: AvailabilityAction): AvailabilityState {
  switch (action.type) {
    case "reset":
      return {
        checkingKey: null,
        probedCap: null,
        checkedAt: null,
        syncOverride: state.syncOverride?.key === action.key ? state.syncOverride : null,
        autoMoveOverride: state.autoMoveOverride?.key === action.key ? state.autoMoveOverride : null,
      };
    case "dropProbe":
      return state.probedCap?.key === action.key ? { ...state, probedCap: null } : state;
    case "startProbe":
      return { ...state, checkingKey: action.key };
    case "finishProbe":
      return {
        ...state,
        checkingKey: state.checkingKey === action.key ? null : state.checkingKey,
        ...(action.cap !== undefined ? { probedCap: { key: action.key, value: action.cap } } : {}),
        ...(action.checkedAt !== undefined ? { checkedAt: { key: action.key, source: null, value: action.checkedAt } } : {}),
      };
    case "setSyncOverride":
      return { ...state, syncOverride: action.value };
    case "setAutoMoveOverride":
      return { ...state, autoMoveOverride: action.value };
  }
}

async function runCapabilityProbe(args: {
  projectRoot: string;
  linkKey: string;
  gen: number;
  probeGenRef: React.RefObject<number>;
  lastAttemptAtRef: React.RefObject<number | null>;
  onLinkUpdatedRef: React.RefObject<(() => void) | undefined>;
  dispatch: React.Dispatch<AvailabilityAction>;
}): Promise<void> {
  const { projectRoot, linkKey, gen, probeGenRef, lastAttemptAtRef, onLinkUpdatedRef, dispatch } = args;
  try {
    const raw = await invoke<unknown>("overleaf_probe_track_changes", { projectRoot });
    if (probeGenRef.current !== gen) return;
    const cap: TrackChangesCapability = raw === "supported" || raw === "unsupported" || raw === "unknown"
      ? raw
      : "unknown";
    dispatch({ type: "finishProbe", key: linkKey, cap, checkedAt: new Date().toISOString() });
    if (cap === "supported" || cap === "unsupported") {
      onLinkUpdatedRef.current?.();
    }
  } catch {
    // Leave prior state intact; lastAttemptAtRef prevents immediate retry loops.
  } finally {
    if (probeGenRef.current === gen) {
      lastAttemptAtRef.current = Date.now();
      dispatch({ type: "finishProbe", key: linkKey });
    }
  }
}

async function runToggleSync(args: {
  projectRoot: string;
  linkKey: string;
  enabled: boolean;
  opGen: number;
  syncGen: number;
  identityGenRef: React.RefObject<number>;
  syncGenRef: React.RefObject<number>;
  syncInFlight: Map<number, number>;
  latestLinkRef: React.RefObject<LinkInput>;
  onLinkUpdatedRef: React.RefObject<(() => void) | undefined>;
  dispatch: React.Dispatch<AvailabilityAction>;
}): Promise<void> {
  const {
    projectRoot, linkKey, enabled, opGen, syncGen,
    identityGenRef, syncGenRef, syncInFlight, latestLinkRef, onLinkUpdatedRef, dispatch,
  } = args;
  syncInFlight.set(opGen, (syncInFlight.get(opGen) ?? 0) + 1);
  try {
    await invoke("overleaf_set_sync_track_changes", { projectRoot, enabled });
    if (identityGenRef.current !== opGen) return;
    if (syncGenRef.current !== syncGen) {
      if (syncInFlight.get(opGen) === 1) onLinkUpdatedRef.current?.();
      return;
    }
    dispatch({
      type: "setSyncOverride",
      value: { key: linkKey, value: enabled, settledLink: latestLinkRef.current },
    });
    onLinkUpdatedRef.current?.();
  } catch (reason) {
    if (identityGenRef.current === opGen && syncGenRef.current !== syncGen && syncInFlight.get(opGen) === 1) {
      onLinkUpdatedRef.current?.();
    }
    throw reason;
  } finally {
    const remaining = (syncInFlight.get(opGen) ?? 1) - 1;
    if (remaining <= 0) syncInFlight.delete(opGen);
    else syncInFlight.set(opGen, remaining);
  }
}

async function runToggleAutoMove(args: {
  projectRoot: string;
  linkKey: string;
  enabled: boolean;
  opGen: number;
  moveGen: number;
  identityGenRef: React.RefObject<number>;
  autoMoveGenRef: React.RefObject<number>;
  autoMoveInFlight: Map<number, number>;
  latestLinkRef: React.RefObject<LinkInput>;
  onLinkUpdatedRef: React.RefObject<(() => void) | undefined>;
  dispatch: React.Dispatch<AvailabilityAction>;
}): Promise<void> {
  const {
    projectRoot, linkKey, enabled, opGen, moveGen,
    identityGenRef, autoMoveGenRef, autoMoveInFlight, latestLinkRef, onLinkUpdatedRef, dispatch,
  } = args;
  autoMoveInFlight.set(opGen, (autoMoveInFlight.get(opGen) ?? 0) + 1);
  dispatch({
    type: "setAutoMoveOverride",
    value: { key: linkKey, value: enabled, settled: false, settledLink: latestLinkRef.current },
  });
  try {
    await invoke("overleaf_set_auto_move_agent_edits", { projectRoot, enabled });
    if (identityGenRef.current !== opGen) return;
    if (autoMoveGenRef.current !== moveGen) {
      if (autoMoveInFlight.get(opGen) === 1) onLinkUpdatedRef.current?.();
      return;
    }
    dispatch({
      type: "setAutoMoveOverride",
      value: { key: linkKey, value: enabled, settled: true, settledLink: latestLinkRef.current },
    });
    onLinkUpdatedRef.current?.();
  } catch (reason) {
    if (identityGenRef.current === opGen && autoMoveGenRef.current === moveGen) {
      dispatch({ type: "setAutoMoveOverride", value: null });
      onLinkUpdatedRef.current?.();
    } else if (identityGenRef.current === opGen && autoMoveInFlight.get(opGen) === 1) {
      onLinkUpdatedRef.current?.();
    }
    throw reason;
  } finally {
    const remaining = (autoMoveInFlight.get(opGen) ?? 1) - 1;
    if (remaining <= 0) autoMoveInFlight.delete(opGen);
    else autoMoveInFlight.set(opGen, remaining);
  }
}

export function useOverleafTrackChangesAvailability(options: {
  projectRoot: string | null;
  status: OverleafStatus | null;
  statusError?: string | null;
  link: LinkInput;
  mode: OverleafSyncMode;
  channel: "off" | "connecting" | "live" | "error";
  channelDetail: string | null;
  permission?: OverleafPermission | null;
  capability?: TrackChangesCapability;
  remoteOn?: boolean;
  linkSettled?: boolean;
  onLinkUpdated?: () => void;
  onReconnectChannel?: () => void;
}) {
  const linkKey = `${options.projectRoot ?? ""}:${options.link?.projectId ?? ""}`;
  const [state, dispatch] = useReducer(availabilityReducer, INITIAL_STATE);
  const checking = state.checkingKey === linkKey;
  const probedCap = state.probedCap?.key === linkKey ? state.probedCap.value : undefined;
  const linkCheckedAt = options.link?.trackChangesCheckedAt ?? null;
  const checkedAt = state.checkedAt?.key === linkKey && (!linkCheckedAt || (state.checkedAt.value ?? "") >= linkCheckedAt)
    ? state.checkedAt.value
    : linkCheckedAt;
  const identityGenRef = useRef(0);
  const syncGenRef = useRef(0);
  const syncInFlightByGenRef = useRef(new Map<number, number>());
  const autoMoveGenRef = useRef(0);
  const autoMoveInFlightByGenRef = useRef(new Map<number, number>());
  const latestLinkRef = useRef<LinkInput>(options.link);
  const probeGenRef = useRef(0);
  const lastAttemptAtRef = useRef<number | null>(null);
  const pendingSessionRefreshRef = useRef(false);
  const prevChannelRef = useRef(options.channel);
  const onLinkUpdatedRef = useRef(options.onLinkUpdated);
  const onReconnectChannelRef = useRef(options.onReconnectChannel);

  useLayoutEffect(() => {
    latestLinkRef.current = options.link;
    onLinkUpdatedRef.current = options.onLinkUpdated;
    onReconnectChannelRef.current = options.onReconnectChannel;
  });

  // Reset probe state when switching projects or linked Overleaf projects.
  useEffect(() => {
    identityGenRef.current += 1;
    syncGenRef.current += 1;
    autoMoveGenRef.current += 1;
    probeGenRef.current += 1;
    lastAttemptAtRef.current = null;
    pendingSessionRefreshRef.current = false;
    dispatch({ type: "reset", key: linkKey });
  }, [linkKey]);

  // Drop stale REST probe override when the realtime channel freshly joins.
  useEffect(() => {
    if (prevChannelRef.current !== "live" && options.channel === "live") {
      dispatch({ type: "dropProbe", key: linkKey });
    }
    prevChannelRef.current = options.channel;
  }, [linkKey, options.channel]);

  const linkSync = Boolean(options.link?.syncTrackChanges);
  const linkAutoMove = Boolean(options.link?.autoMoveAgentEdits);
  const syncOverrideActive = state.syncOverride !== null
    && state.syncOverride.key === linkKey
    && options.link === state.syncOverride.settledLink
    && state.syncOverride.value !== linkSync;
  const autoMoveOverrideActive = state.autoMoveOverride !== null
    && state.autoMoveOverride.key === linkKey
    && (!state.autoMoveOverride.settled
      || (options.link === state.autoMoveOverride.settledLink
        && state.autoMoveOverride.value !== linkAutoMove));
  const syncEnabled = syncOverrideActive ? state.syncOverride!.value : linkSync;
  const autoMoveAgent = autoMoveOverrideActive ? state.autoMoveOverride!.value : linkAutoMove;

  const effectiveCap = probedCap && probedCap !== "unknown"
    ? probedCap
    : options.capability;

  const availability = evaluateTrackChangesAvailability({
    link: options.link,
    status: options.status,
    statusError: options.statusError,
    mode: options.mode,
    channel: options.channel,
    channelDetail: options.channelDetail,
    checking,
    permission: options.permission,
    capability: effectiveCap,
    remoteOn: options.remoteOn,
  });

  const canProbeRest = Boolean(
    options.projectRoot
    && options.link
    && options.link.syncVia !== "git"
    && !options.link.paused
    && options.status?.connected
    && !options.status.expired
    && overleafLinkMatchesSession(options.status.host, options.link.host),
  );
  const latestAvailabilityRef = useRef(availability);
  const latestRef = useRef({ canProbeRest, mode: options.mode, channel: options.channel });
  useLayoutEffect(() => {
    latestAvailabilityRef.current = availability;
    latestRef.current = { canProbeRest, mode: options.mode, channel: options.channel };
  });

  const refresh = useCallback(async (manual = true) => {
    const projectRoot = options.projectRoot;
    if (!projectRoot) return;
    if (!latestRef.current.canProbeRest) {
      if (manual) onLinkUpdatedRef.current?.();
      return;
    }
    if (
      latestRef.current.mode === "live"
      && (latestRef.current.channel === "error" || (manual && latestRef.current.channel === "off"))
    ) {
      onReconnectChannelRef.current?.();
    }
    probeGenRef.current += 1;
    const gen = probeGenRef.current;
    dispatch({ type: "startProbe", key: linkKey });
    await runCapabilityProbe({
      projectRoot,
      linkKey,
      gen,
      probeGenRef,
      lastAttemptAtRef,
      onLinkUpdatedRef,
      dispatch,
    });
  }, [linkKey, options.projectRoot]);

  // Auto-refresh on session change.
  useEffect(() => onOverleafSessionChanged(() => {
    pendingSessionRefreshRef.current = true;
    onLinkUpdatedRef.current?.();
  }), []);
  useEffect(() => {
    if (!pendingSessionRefreshRef.current || options.status === null) return;
    if (options.status.connected && !options.status.expired && options.linkSettled === false) return;
    pendingSessionRefreshRef.current = false;
    if (canProbeRest) void refresh(false);
  }, [canProbeRest, options.linkSettled, options.status, refresh]);

  // Auto-refresh when stale (>15 min) and previously unsupported/offline/checking.
  const maybeRefreshStale = useCallback(() => {
    if (checking || !options.projectRoot || !canProbeRest) return;
    const retryOffline = availability.kind === "channelOffline" && options.channel === "error";
    const retryChecking = availability.kind === "checking" && options.channel === "live" && options.status !== null;
    if (availability.kind !== "planUnsupported" && !retryOffline && !retryChecking) {
      return;
    }
    const persistedAt = checkedAt ? Date.parse(checkedAt) : NaN;
    const lastAttempt = lastAttemptAtRef.current ?? 0;
    const newest = Math.max(Number.isFinite(persistedAt) ? persistedAt : 0, lastAttempt);
    const age = newest > 0 ? Date.now() - newest : Infinity;
    if (age >= STALE_CHECK_MS) {
      void refresh(false);
    }
  }, [availability.kind, canProbeRest, checkedAt, checking, options.channel, options.projectRoot, options.status, refresh]);

  useEffect(() => {
    maybeRefreshStale();
  }, [maybeRefreshStale]);

  useEffect(() => {
    const onFocus = () => maybeRefreshStale();
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
  }, [maybeRefreshStale]);

  const setSyncEnabled = useCallback((enabled: boolean): Promise<void> => {
    const projectRoot = options.projectRoot;
    if (!projectRoot) return Promise.resolve();
    const currentAvailability = latestAvailabilityRef.current;
    if (enabled && currentAvailability.kind !== "available") {
      return Promise.reject(new Error(availabilityReason(currentAvailability) ?? i18n._(msg`Overleaf Review sync is currently unavailable.`)));
    }
    return runToggleSync({
      projectRoot,
      linkKey,
      enabled,
      opGen: identityGenRef.current,
      syncGen: ++syncGenRef.current,
      identityGenRef,
      syncGenRef,
      syncInFlight: syncInFlightByGenRef.current,
      latestLinkRef,
      onLinkUpdatedRef,
      dispatch,
    });
  }, [options.projectRoot, linkKey]);

  const setAutoMoveAgent = useCallback((enabled: boolean): Promise<void> => {
    const projectRoot = options.projectRoot;
    if (!projectRoot) return Promise.resolve();
    if (enabled) {
      const currentAvailability = latestAvailabilityRef.current;
      if (currentAvailability.kind !== "available" || !syncEnabled) {
        return Promise.reject(new Error(
          availabilityReason(currentAvailability)
            ?? i18n._(msg`Turn on Overleaf Review sync before enabling automatic moving.`),
        ));
      }
    }
    return runToggleAutoMove({
      projectRoot,
      linkKey,
      enabled,
      opGen: identityGenRef.current,
      moveGen: ++autoMoveGenRef.current,
      identityGenRef,
      autoMoveGenRef,
      autoMoveInFlight: autoMoveInFlightByGenRef.current,
      latestLinkRef,
      onLinkUpdatedRef,
      dispatch,
    });
  }, [options.projectRoot, linkKey, syncEnabled]);

  return {
    availability,
    reason: availabilityReason(availability),
    checking,
    checkedAt,
    syncEnabled,
    autoMoveAgent,
    refresh,
    setSyncEnabled,
    setAutoMoveAgent,
  };
}
