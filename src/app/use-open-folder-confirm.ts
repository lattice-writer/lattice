import { useCallback, useEffect, useMemo, useReducer, type RefObject } from "react";
import { useLingui } from "@lingui/react/macro";
import { invoke } from "@tauri-apps/api/core";
import type { PendingOpenConfirmation, ProjectSnapshot } from "../app-types";
import { toMessage } from "../app-utils";
import type { OpenFolderConfirmChoice, OpenFolderConfirmRequest } from "../project/open-folder-confirm-dialog";
import { showError } from "./notify";
import { listenInThisWindow } from "./window-events";

export type OpenFolderConfirmDeps = {
  projectRef: RefObject<ProjectSnapshot | null>;
  openDocument: (path: string) => Promise<unknown>;
  chooseExisting: (inThisWindow?: boolean) => Promise<void>;
  openWindow: (
    path: string,
    here?: (path: string) => Promise<unknown>,
    initialFile?: string | null,
  ) => Promise<string | null>;
  openInThisWindow: (path: string, onError?: () => void) => Promise<boolean>;
  holdWindow: <T>(refused: T, task: () => Promise<T>) => Promise<T>;
  setBusyLabel: (label: string | null) => void;
  startProjectTransition: () => Promise<boolean>;
  cancelProjectTransition: () => void;
  enterProject: (snapshot: ProjectSnapshot, options?: { initialFile?: string | null }) => Promise<void>;
};

/**
 * Manages the loose/shared-folder open confirmation prompt shown when a user
 * double-clicks a `.tex` file directly inside Home, Desktop, Downloads,
 * Documents, a drive root, or a system temporary folder.
 */
export function useOpenFolderConfirm(deps: OpenFolderConfirmDeps) {
  const { t } = useLingui();
  const [pending, setPending] = useReducer(
    (_: PendingOpenConfirmation | null, next: PendingOpenConfirmation | null) => next,
    null,
  );
  const {
    projectRef, openDocument, chooseExisting, openWindow, openInThisWindow,
    holdWindow, setBusyLabel, startProjectTransition, cancelProjectTransition, enterProject,
  } = deps;

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | null = null;
    void listenInThisWindow<PendingOpenConfirmation>("open-target-confirm", ({ payload }) => {
      setPending(payload);
    }).then((stop) => {
      if (disposed) stop();
      else unlisten = stop;
    });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  const answer = useCallback((choice: OpenFolderConfirmChoice) => {
    const target = pending;
    setPending(null);
    if (!target || choice === "cancel") return;
    if (choice === "choose") {
      void chooseExisting(false);
      return;
    }
    void (async () => {
      const currentRoot = projectRef.current?.root;
      if (currentRoot) {
        if (currentRoot === target.projectRoot) {
          if (target.file) await openDocument(target.file);
          return;
        }
        await openWindow(target.projectRoot, openInThisWindow, target.file);
        return;
      }
      await holdWindow(false, async () => {
        setBusyLabel(t`Opening project…`);
        try {
          if (!await startProjectTransition()) return false;
          const snapshot = await invoke<ProjectSnapshot>("open_project", { path: target.projectRoot });
          await enterProject(snapshot, { initialFile: target.file ?? null });
          return true;
        } catch (reason) {
          cancelProjectTransition();
          showError(toMessage(reason));
          return false;
        } finally {
          setBusyLabel(null);
        }
      });
    })();
  }, [
    cancelProjectTransition, chooseExisting, enterProject, holdWindow, openDocument,
    openInThisWindow, openWindow, pending, projectRef, setBusyLabel, startProjectTransition, t,
  ]);

  const request = useMemo<OpenFolderConfirmRequest | null>(
    () => (pending ? { pending, answer } : null),
    [answer, pending],
  );

  return { request, setPending };
}
