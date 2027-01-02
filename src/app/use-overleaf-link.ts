import { invoke } from "@tauri-apps/api/core";
import { openUrl } from "@tauri-apps/plugin-opener";
import { useCallback, useEffect, useLayoutEffect, useReducer, useRef, type RefObject } from "react";
import { useLingui } from "@lingui/react/macro";
import type { OverleafLink, OverleafStatus, ProjectSnapshot } from "../app-types";
import { toMessage } from "../app-utils";
import type { OverleafLinkFor } from "../overleaf/overleaf-connection-store";
import { onOverleafSessionChanged } from "../overleaf/overleaf-realtime-listen";
import { showError } from "./notify";
import { readOverleafLink } from "./read-overleaf-link";

type WorkspaceMeta = {
  status: OverleafStatus | null;
  statusError: string | null;
  linkSettledRoot: string | null;
};
type WorkspaceMetaAction =
  | { type: "status"; status: OverleafStatus | null; error: string | null }
  | { type: "linkSettled"; root: string | null };

function workspaceMetaReducer(state: WorkspaceMeta, action: WorkspaceMetaAction): WorkspaceMeta {
  switch (action.type) {
    case "status":
      return state.status === action.status && state.statusError === action.error
        ? state
        : { ...state, status: action.status, statusError: action.error };
    case "linkSettled":
      return state.linkSettledRoot === action.root ? state : { ...state, linkSettledRoot: action.root };
  }
}

export type OverleafLinkStateDeps = {
  project: ProjectSnapshot | null;
  projectRef: RefObject<ProjectSnapshot | null>;
  projectOperationGenerationRef: RefObject<number>;
  overleafSyncingRef: RefObject<boolean>;
  mountedRef: RefObject<boolean>;
  overleafLinkLoadGenerationRef: RefObject<number>;
  overleafLinkLoadedRootRef: RefObject<string | null>;
  pendingPreLinkPathsRef: RefObject<Set<string>>;
  prevLinkKeyRef: RefObject<string | null>;
  holdPendingPreLinkRef: RefObject<(root: string, pending: readonly string[]) => void>;
  setOverleafLinkFor: (link: OverleafLinkFor | null) => void;
  overleafLink: OverleafLink | null;
  save: () => Promise<boolean>;
  holdSyncGate: () => () => void;
  projectGuard: (root: string, generation: number) => () => boolean;
};

export function useOverleafLinkState(deps: OverleafLinkStateDeps) {
  const {
    project, projectRef, projectOperationGenerationRef, overleafSyncingRef, mountedRef,
    overleafLinkLoadGenerationRef, overleafLinkLoadedRootRef, pendingPreLinkPathsRef, prevLinkKeyRef,
    holdPendingPreLinkRef, setOverleafLinkFor, overleafLink, save, holdSyncGate, projectGuard,
  } = deps;
  const { t } = useLingui();

  const [meta, dispatchMeta] = useReducer(workspaceMetaReducer, {
    status: null,
    statusError: null,
    linkSettledRoot: null,
  });
  const statusLoadGenRef = useRef(0);
  const linkReadRetriesRef = useRef(0);
  const linkReadRetryTimerRef = useRef<number | null>(null);
  const loadOverleafLinkRef = useRef<(root: string) => void>(() => {});

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      if (linkReadRetryTimerRef.current !== null) {
        window.clearTimeout(linkReadRetryTimerRef.current);
        linkReadRetryTimerRef.current = null;
      }
    };
  }, [mountedRef]);

  const loadOverleafLink = useCallback((root: string) => {
    const generation = ++overleafLinkLoadGenerationRef.current;
    const readFailed = Symbol("readFailed");
    if (linkReadRetryTimerRef.current !== null) {
      window.clearTimeout(linkReadRetryTimerRef.current);
      linkReadRetryTimerRef.current = null;
    }
    void readOverleafLink(root).catch(() => readFailed).then((linkFor) => {
      if (!mountedRef.current || generation !== overleafLinkLoadGenerationRef.current || projectRef.current?.root !== root) return;
      if (typeof linkFor === "symbol") {
        const attempt = linkReadRetriesRef.current;
        if (attempt < 3) {
          linkReadRetriesRef.current = attempt + 1;
          linkReadRetryTimerRef.current = window.setTimeout(() => {
            linkReadRetryTimerRef.current = null;
            if (mountedRef.current && projectRef.current?.root === root) loadOverleafLinkRef.current(root);
          }, 2_000 * (2 ** attempt));
        } else {
          showError(t`Could not read the Overleaf project link. Refresh or reopen the project to retry.`);
        }
        return;
      }
      linkReadRetriesRef.current = 0;
      overleafLinkLoadedRootRef.current = root;
      dispatchMeta({ type: "linkSettled", root });
      const pending = [...pendingPreLinkPathsRef.current];
      pendingPreLinkPathsRef.current.clear();
      if (linkFor?.link.syncTrackChanges && !linkFor.link.autoMoveAgentEdits && pending.length > 0) {
        holdPendingPreLinkRef.current(root, pending);
      }
      setOverleafLinkFor(linkFor);
    });
  }, [holdPendingPreLinkRef, mountedRef, overleafLinkLoadGenerationRef, overleafLinkLoadedRootRef, pendingPreLinkPathsRef, projectRef, setOverleafLinkFor, t]);
  useLayoutEffect(() => {
    loadOverleafLinkRef.current = loadOverleafLink;
  }, [loadOverleafLink]);

  useEffect(() => {
    overleafLinkLoadedRootRef.current = null;
    linkReadRetriesRef.current = 0;
    if (linkReadRetryTimerRef.current !== null) {
      window.clearTimeout(linkReadRetryTimerRef.current);
      linkReadRetryTimerRef.current = null;
    }
    pendingPreLinkPathsRef.current.clear();
    prevLinkKeyRef.current = null;
    setOverleafLinkFor(null);
    if (project?.root) loadOverleafLink(project.root);
    return () => {
      overleafLinkLoadGenerationRef.current += 1;
      if (linkReadRetryTimerRef.current !== null) {
        window.clearTimeout(linkReadRetryTimerRef.current);
        linkReadRetryTimerRef.current = null;
      }
    };
  }, [loadOverleafLink, overleafLinkLoadGenerationRef, overleafLinkLoadedRootRef, pendingPreLinkPathsRef, prevLinkKeyRef, project?.root, setOverleafLinkFor]);

  const refreshOverleafLink = useCallback(() => {
    const root = projectRef.current?.root;
    if (root) loadOverleafLink(root);
    const statusGen = ++statusLoadGenRef.current;
    void invoke<OverleafStatus>("overleaf_status").then(
      (next) => {
        if (!mountedRef.current || statusLoadGenRef.current !== statusGen) return;
        dispatchMeta({ type: "status", status: next, error: null });
      },
      (reason) => {
        if (!mountedRef.current || statusLoadGenRef.current !== statusGen) return;
        dispatchMeta({ type: "status", status: null, error: toMessage(reason) });
      },
    );
  }, [loadOverleafLink, mountedRef, projectRef]);

  useEffect(() => {
    const statusGen = ++statusLoadGenRef.current;
    void invoke<OverleafStatus>("overleaf_status").then(
      (next) => {
        if (!mountedRef.current || statusLoadGenRef.current !== statusGen) return;
        dispatchMeta({ type: "status", status: next, error: null });
      },
      (reason) => {
        if (!mountedRef.current || statusLoadGenRef.current !== statusGen) return;
        dispatchMeta({ type: "status", status: null, error: toMessage(reason) });
      },
    );
  }, [mountedRef, project?.root]);

  useEffect(() => onOverleafSessionChanged(refreshOverleafLink), [refreshOverleafLink]);

  const publishProjectToOverleaf = useCallback(async (projectName: string): Promise<boolean> => {
    if (!project || overleafSyncingRef.current) return false;
    const publishRoot = project.root;
    const stillCurrent = projectGuard(publishRoot, projectOperationGenerationRef.current);
    const release = holdSyncGate();
    return save().then(async (saved) => {
      if (!saved || !stillCurrent()) return false;
      const link = await invoke<OverleafLink>("overleaf_publish_project", { projectRoot: publishRoot, projectName });
      if (!stillCurrent()) return false;
      setOverleafLinkFor({ root: publishRoot, link, active: true });
      return true;
    }).finally(release);
  }, [holdSyncGate, overleafSyncingRef, project, projectGuard, projectOperationGenerationRef, save, setOverleafLinkFor]);

  const openCurrentOverleafProject = useCallback(() => {
    if (!overleafLink) return;
    try {
      const url = new URL(`/project/${encodeURIComponent(overleafLink.projectId)}`, overleafLink.host);
      void openUrl(url.toString()).catch((reason) => {
        showError(t`Could not open the project on Overleaf: ${toMessage(reason)}`);
      });
    } catch {
      showError(t`Could not open the project because its Overleaf host is invalid.`);
    }
  }, [overleafLink, t]);

  return { meta, refreshOverleafLink, publishProjectToOverleaf, openCurrentOverleafProject };
}
