import { useEffect, type RefObject } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { PendingOpenConfirmation, ProjectSnapshot } from "../app-types";
import { toMessage } from "../app-utils";
import { loadRecentProjects } from "../settings/app-settings";
import { showError } from "./notify";
import { loadWindowProjectGroup, windowProjects } from "./window-projects";

export type InitialProject = "project" | "empty" | "closed" | "failed";

/**
 * Ask the backend once, as the window boots, for the project it was opened
 * with, and enter it. `probe` answers the launch reopen, which waits for this.
 */
export function useInitialProject({ probe, enterProjectRef, depsRef, setPendingOpenConfirm }: {
  probe: { resolve: (result: InitialProject) => void };
  enterProjectRef: RefObject<(snapshot: ProjectSnapshot) => Promise<void>>;
  depsRef: RefObject<{ showGetStarted: () => void }>;
  setPendingOpenConfirm: (pending: PendingOpenConfirmation) => void;
}) {
  useEffect(() => {
    let active = true;
    // Boot once. Depending on `enterProject` re-ran this whenever that callback
    // identity churned (after every build/load), which cleared the PDF and
    // restarted compile → endless “Rendering PDF…”.
    const savedTabs = loadWindowProjectGroup();
    // The backend takes the recent projects on the first launch of a version
    // that keeps shell escape per computer, so this goes before any open.
    const recentProjects = loadRecentProjects().map((project) => project.path);
    void invoke<ProjectSnapshot | null>("initial_project", { recentProjects })
      .then(async (snapshot) => {
        const group = await savedTabs;
        if (!snapshot) {
          const pending = await invoke<PendingOpenConfirmation | null>("take_pending_open_confirmation")
            .catch(() => null);
          if (pending) {
            probe.resolve("closed");
            if (active) setPendingOpenConfirm(pending);
            return;
          }
        }
        probe.resolve(snapshot ? "project" : group?.activeRoot === null ? "closed" : "empty");
        if (!active || !snapshot) return;
        if (group?.activeRoot === snapshot.root) windowProjects.restore(group.projects);
        await enterProjectRef.current(snapshot);
        // The website's demo opens on the tutorial: its visitors start with the checklist.
        if (import.meta.env.LATTICE_WEB_DEMO && active) depsRef.current.showGetStarted();
      })
      .catch((reason) => {
        probe.resolve("failed");
        if (active) showError(toMessage(reason));
      });
    return () => {
      active = false;
    };
    // All are stable (a useState value and refs) — listed to satisfy the lint
    // without changing the boot-once behavior.
  }, [depsRef, enterProjectRef, probe, setPendingOpenConfirm]);
}
