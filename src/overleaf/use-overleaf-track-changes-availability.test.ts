import { renderHook, act, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import {
  availabilityReason,
  evaluateTrackChangesAvailability,
  useOverleafTrackChangesAvailability,
} from "./use-overleaf-track-changes-availability";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("./overleaf-realtime-listen", () => ({ onOverleafSessionChanged: () => () => {} }));

beforeEach(() => {
  vi.mocked(invoke).mockReset();
});

const baseLink = {
  projectId: "p1",
  projectName: "Paper",
  host: "https://www.overleaf.com",
  lastSync: null,
  paused: false,
  syncVia: "rest" as const,
  permission: "owner",
  trackChangesCapability: "supported",
};

const connected = {
  connected: true,
  expired: false,
  host: "https://www.overleaf.com",
  email: "me@example.edu",
  name: "Me",
};

describe("evaluateTrackChangesAvailability", () => {
  it("evaluates every pre-check state in priority order", () => {
    expect(evaluateTrackChangesAvailability({
      link: null, status: null, mode: "live", channel: "off", channelDetail: null, checking: false,
    })).toEqual({ kind: "notLinked" });

    expect(evaluateTrackChangesAvailability({
      link: { ...baseLink, syncVia: "git" }, status: connected, mode: "live", channel: "off", channelDetail: null, checking: false,
    })).toEqual({ kind: "gitBridge" });

    expect(evaluateTrackChangesAvailability({
      link: { ...baseLink, paused: true }, status: connected, mode: "live", channel: "live", channelDetail: null, checking: false,
    })).toEqual({ kind: "syncPaused" });

    expect(evaluateTrackChangesAvailability({
      link: baseLink, status: null, statusError: "Keychain locked", mode: "live", channel: "live", channelDetail: null, checking: false,
    })).toEqual({ kind: "channelOffline", reason: "Keychain locked" });

    expect(evaluateTrackChangesAvailability({
      link: baseLink, status: { ...connected, expired: true }, mode: "live", channel: "live", channelDetail: null, checking: false,
    })).toEqual({ kind: "sessionExpired" });

    expect(evaluateTrackChangesAvailability({
      link: baseLink, status: { ...connected, connected: false }, mode: "live", channel: "live", channelDetail: null, checking: false,
    })).toEqual({ kind: "signedOut" });

    expect(evaluateTrackChangesAvailability({
      link: baseLink, status: { ...connected, host: "https://other.example" }, mode: "live", channel: "live", channelDetail: null, checking: false,
    })).toEqual({ kind: "hostMismatch", host: "https://www.overleaf.com" });

    expect(evaluateTrackChangesAvailability({
      link: baseLink, status: connected, mode: "manual", channel: "live", channelDetail: null, checking: false,
    })).toEqual({ kind: "manualSyncMode" });

    expect(evaluateTrackChangesAvailability({
      link: baseLink, status: connected, mode: "live", channel: "connecting", channelDetail: null, checking: false,
    })).toEqual({ kind: "checking" });

    expect(evaluateTrackChangesAvailability({
      link: baseLink, status: connected, mode: "live", channel: "error", channelDetail: "offline", checking: false,
    })).toEqual({ kind: "channelOffline", reason: "offline" });

    expect(evaluateTrackChangesAvailability({
      link: { ...baseLink, permission: "unknown" }, status: connected, mode: "live", channel: "live", channelDetail: null, checking: false,
    })).toEqual({ kind: "checking" });

    expect(evaluateTrackChangesAvailability({
      link: baseLink, status: connected, mode: "live", channel: "live", channelDetail: null, checking: false, permission: "unknown",
    })).toEqual({ kind: "checking" });

    expect(evaluateTrackChangesAvailability({
      link: baseLink, status: connected, mode: "live", channel: "live", channelDetail: null, checking: false, permission: "readOnly",
    })).toEqual({ kind: "readOnly" });

    expect(evaluateTrackChangesAvailability({
      link: baseLink, status: connected, mode: "live", channel: "live", channelDetail: null, checking: false, permission: "review", capability: "supported",
    })).toEqual({ kind: "readOnly", reviewer: true });

    expect(evaluateTrackChangesAvailability({
      link: { ...baseLink, trackChangesCapability: "unsupported" }, status: connected, mode: "live", channel: "live", channelDetail: null, checking: false, permission: "owner",
    })).toEqual({ kind: "planUnsupported" });

    expect(evaluateTrackChangesAvailability({
      link: { ...baseLink, trackChangesCapability: "unknown" }, status: connected, mode: "live", channel: "live", channelDetail: null, checking: false, permission: "owner",
    })).toEqual({ kind: "checking" });

    const owner = evaluateTrackChangesAvailability({
      link: baseLink, status: connected, mode: "live", channel: "live", channelDetail: null, checking: false, permission: "owner", capability: "supported", remoteOn: true,
    });
    expect(owner).toEqual({ kind: "available", remoteOn: true, canAccept: true });
    expect(availabilityReason(owner)).toBeNull();
  });

  it("explains unavailable states with actionable notes", () => {
    expect(availabilityReason({ kind: "planUnsupported" })).toContain("Local Track Changes still works");
    expect(availabilityReason({ kind: "channelOffline", reason: "timeout" })).toContain("timeout");
    expect(availabilityReason({ kind: "gitBridge" })).toContain("Git bridge");
    expect(availabilityReason({ kind: "readOnly" })).toContain("read-only");
  });
});

describe("useOverleafTrackChangesAvailability", () => {
  it("does not loop infinitely when probe fails and resets state on project switch", async () => {
    vi.mocked(invoke).mockRejectedValue(new Error("network down"));
    const { result, rerender } = renderHook(
      (props: { projectRoot: string; link: typeof baseLink }) => useOverleafTrackChangesAvailability({
        projectRoot: props.projectRoot,
        status: connected,
        link: props.link,
        mode: "live",
        channel: "error",
        channelDetail: "offline",
      }),
      { initialProps: { projectRoot: "/tmp/a", link: { ...baseLink, trackChangesCapability: "unknown" } } },
    );

    await waitFor(() => expect(invoke).toHaveBeenCalledTimes(1));
    await act(async () => {
      await Promise.resolve();
    });
    expect(invoke).toHaveBeenCalledTimes(1);

    vi.mocked(invoke).mockResolvedValueOnce("supported");
    rerender({ projectRoot: "/tmp/b", link: { ...baseLink, projectId: "p2", trackChangesCapability: "unknown" } });
    await waitFor(() => expect(invoke).toHaveBeenCalledTimes(2));
    expect(result.current.availability.kind).not.toBe("planUnsupported");
  });

  it("derives syncEnabled and autoMoveAgent synchronously from link across load and switch", () => {
    const { result, rerender } = renderHook(
      (props: { projectRoot: string; link: (typeof baseLink & { syncTrackChanges?: boolean; autoMoveAgentEdits?: boolean }) | null }) => useOverleafTrackChangesAvailability({
        projectRoot: props.projectRoot,
        status: connected,
        link: props.link,
        mode: "live",
        channel: "live",
        channelDetail: null,
        permission: "owner",
        capability: "supported",
      }),
      { initialProps: { projectRoot: "/tmp/a", link: null as (typeof baseLink & { syncTrackChanges?: boolean; autoMoveAgentEdits?: boolean }) | null } },
    );

    expect(result.current.syncEnabled).toBe(false);
    expect(result.current.autoMoveAgent).toBe(false);

    // Link resolves with syncTrackChanges=true, autoMoveAgentEdits=false -> immediately visible.
    rerender({
      projectRoot: "/tmp/a",
      link: { ...baseLink, projectId: "p1", syncTrackChanges: true, autoMoveAgentEdits: false },
    });
    expect(result.current.syncEnabled).toBe(true);
    expect(result.current.autoMoveAgent).toBe(false);

    // Switch directly to project B with autoMove=true -> immediately reflects B.
    rerender({
      projectRoot: "/tmp/b",
      link: { ...baseLink, projectId: "p2", syncTrackChanges: true, autoMoveAgentEdits: true },
    });
    expect(result.current.syncEnabled).toBe(true);
    expect(result.current.autoMoveAgent).toBe(true);

    // Switch directly to project C with autoMove=false -> never leaks B's true.
    rerender({
      projectRoot: "/tmp/c",
      link: { ...baseLink, projectId: "p3", syncTrackChanges: true, autoMoveAgentEdits: false },
    });
    expect(result.current.syncEnabled).toBe(true);
    expect(result.current.autoMoveAgent).toBe(false);
  });

  it("refreshes link truth when a newer setAutoMoveAgent fails after an older call succeeded, and guards overlapping setSyncEnabled", async () => {
    const deferred: { command: string; enabled: boolean; resolve: () => void; reject: (err: unknown) => void }[] = [];
    vi.mocked(invoke).mockImplementation(((command: string, args?: unknown) => {
      if (command === "overleaf_set_auto_move_agent_edits" || command === "overleaf_set_sync_track_changes") {
        const enabled = Boolean((args as { enabled?: boolean } | undefined)?.enabled);
        return new Promise<null>((resolve, reject) => {
          deferred.push({ command, enabled, resolve: () => resolve(null), reject });
        });
      }
      return Promise.resolve(null);
    }) as typeof invoke);

    const onLinkUpdated = vi.fn();
    const stableLink = { ...baseLink, projectId: "p1", syncTrackChanges: true, autoMoveAgentEdits: false };
    const { result } = renderHook(() => useOverleafTrackChangesAvailability({
      projectRoot: "/tmp/a",
      status: connected,
      link: stableLink,
      mode: "live",
      channel: "live",
      channelDetail: null,
      permission: "owner",
      capability: "supported",
      onLinkUpdated,
    }));

    // M3 scenario 1: autoMove Call 1 (true) succeeds, Call 2 (false) fails -> onLinkUpdated MUST fire on catch.
    let p1!: Promise<void>;
    let p2!: Promise<void>;
    act(() => {
      p1 = result.current.setAutoMoveAgent(true);
      p2 = result.current.setAutoMoveAgent(false);
    });
    expect(deferred.length).toBe(2);
    await act(async () => {
      deferred[0]!.resolve();
      await p1;
    });
    expect(onLinkUpdated).not.toHaveBeenCalled();
    await act(async () => {
      deferred[1]!.reject(new Error("disk error"));
      await expect(p2).rejects.toThrow("disk error");
    });
    expect(onLinkUpdated).toHaveBeenCalledTimes(1);

    // M3 scenario 2: setSyncEnabled Call 1 (true) resolves AFTER Call 2 (false) -> stale true MUST NOT win.
    let s1!: Promise<void>;
    let s2!: Promise<void>;
    act(() => {
      s1 = result.current.setSyncEnabled(true);
      s2 = result.current.setSyncEnabled(false);
    });
    await act(async () => {
      deferred[3]!.resolve();
      await s2;
    });
    expect(result.current.syncEnabled).toBe(false);
    await act(async () => {
      deferred[2]!.resolve();
      await s1;
    });
    expect(result.current.syncEnabled).toBe(false);
  });

  it("clears syncOverride and autoMoveOverride when a fresh link snapshot disagrees", async () => {
    vi.mocked(invoke).mockResolvedValue(null);
    const initialLink = { ...baseLink, projectId: "p1", syncTrackChanges: false, autoMoveAgentEdits: false };
    const { result, rerender } = renderHook(
      (props: { link: typeof initialLink }) => useOverleafTrackChangesAvailability({
        projectRoot: "/tmp/a",
        status: connected,
        link: props.link,
        mode: "live",
        channel: "live",
        channelDetail: null,
        permission: "owner",
        capability: "supported",
      }),
      { initialProps: { link: initialLink } },
    );

    await act(async () => {
      await result.current.setSyncEnabled(true);
    });
    expect(result.current.syncEnabled).toBe(true);

    // Another window turned sync off; a fresh link object arrives with false.
    const reloadedSyncOff = { ...initialLink, syncTrackChanges: false };
    rerender({ link: reloadedSyncOff });
    await waitFor(() => expect(result.current.syncEnabled).toBe(false));

    // Now enable sync + auto-move, then deliver a fresh link snapshot with autoMoveAgentEdits=false.
    const syncedLink = { ...initialLink, syncTrackChanges: true, autoMoveAgentEdits: false };
    rerender({ link: syncedLink });
    await waitFor(() => expect(result.current.syncEnabled).toBe(true));
    await act(async () => {
      await result.current.setAutoMoveAgent(true);
    });
    expect(result.current.autoMoveAgent).toBe(true);
    rerender({ link: { ...syncedLink, autoMoveAgentEdits: false } });
    await waitFor(() => expect(result.current.autoMoveAgent).toBe(false));
  });

  it("scopes syncInFlight tracking per project generation so a hanging toggle on A cannot suppress B's refresh", async () => {
    const deferred: Array<{ resolve: () => void }> = [];
    vi.mocked(invoke).mockImplementation(async (command: string) => {
      if (command === "overleaf_set_sync_track_changes") {
        return new Promise<null>((resolve) => {
          deferred.push({ resolve: () => resolve(null) });
        });
      }
      return null;
    });
    const onLinkUpdated = vi.fn();
    const linkA = { ...baseLink, projectId: "pA", syncTrackChanges: false };
    const linkB = { ...baseLink, projectId: "pB", syncTrackChanges: false };
    const { result, rerender } = renderHook(
      (props: { root: string; link: typeof linkA }) => useOverleafTrackChangesAvailability({
        projectRoot: props.root,
        status: connected,
        link: props.link,
        mode: "live",
        channel: "live",
        channelDetail: null,
        permission: "owner",
        capability: "supported",
        onLinkUpdated,
      }),
      { initialProps: { root: "/tmp/a", link: linkA } },
    );

    // Hang a toggle on Project A.
    let hangingA!: Promise<void>;
    act(() => {
      hangingA = result.current.setSyncEnabled(true);
    });
    expect(deferred).toHaveLength(1);

    // Switch to Project B and issue two toggles where the first settles last.
    rerender({ root: "/tmp/b", link: linkB });
    let b1!: Promise<void>;
    let b2!: Promise<void>;
    act(() => {
      b1 = result.current.setSyncEnabled(true);
      b2 = result.current.setSyncEnabled(false);
    });
    expect(deferred).toHaveLength(3);

    await act(async () => {
      deferred[2]!.resolve();
      await b2;
    });
    expect(onLinkUpdated).toHaveBeenCalledTimes(1);

    await act(async () => {
      deferred[1]!.resolve();
      await b1;
    });
    // Must still trigger onLinkUpdated on B even though A's call is still hanging.
    expect(onLinkUpdated).toHaveBeenCalledTimes(2);

    await act(async () => {
      deferred[0]!.resolve();
      await hangingA;
    });
  });
});
