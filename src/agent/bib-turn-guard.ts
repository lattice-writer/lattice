// The bibliography turn guard's front end (src-tauri/lattice-core/src/bib_turn_guard.rs).
// Where the Agent runs without the sandbox that refuses .bib writes, Lattice
// remembers each bibliography when a turn starts and, when the turn ends,
// puts back what the Agent changed on its own. Those changes wait here for
// the writer's review (agent-bib-review-sheet.tsx). The Rust side decides
// whether a project is guarded at all: `begin` answers false where the sandbox
// keeps the bibliographies, and nothing here runs then.
import { invoke } from "@tauri-apps/api/core";
import { useSyncExternalStore } from "react";
import { msg } from "@lingui/core/macro";
import { toMessage } from "../app-utils";
import { showError } from "../app/notify";
import { i18n } from "../i18n";

/** One bibliography the Agent changed by its own route: before, and as it left it. `null` is no file. */
export type HeldBibliography = { path: string; baseline: string | null; agent: string | null };

export type BibReview = { root: string; held: HeldBibliography[] };

type Guarded = {
  /** Threads with a live turn in the project. The guard ends when the last one does. */
  running: Set<string>;
  /** Whether `begin` found the project guarded; an unguarded one is left alone. */
  guarded: boolean;
  /** The call in flight that settles the guard, which a sync of the checkpoint waits for. */
  settling: Promise<unknown>;
};

const projects = new Map<string, Guarded>();
let review: BibReview | null = null;
const listeners = new Set<() => void>();

function publish(next: BibReview | null) {
  review = next;
  for (const listener of listeners) listener();
}

/** The review waiting for the writer, if any. */
export function useBibReview(): BibReview | null {
  return useSyncExternalStore(
    (listener) => { listeners.add(listener); return () => { listeners.delete(listener); }; },
    () => review,
    () => null,
  );
}

export function closeBibReview() {
  publish(null);
}

/** Put a review in front of the writer: `held` is what the project still has waiting. */
export function showBibReview(root: string, held: HeldBibliography[]) {
  publish(held.length ? { root, held } : null);
}

/** A turn of `threadId` started in the project at `root`: guard it if it needs guarding. */
export function beginBibTurn(root: string, threadId: string): Promise<unknown> {
  let project = projects.get(root);
  if (!project) {
    project = { running: new Set(), guarded: true, settling: Promise.resolve() };
    projects.set(root, project);
  }
  const state = project;
  if (state.running.has(threadId)) return state.settling;
  const first = state.running.size === 0;
  state.running.add(threadId);
  if (!first) return state.settling;
  state.settling = state.settling.then(() => invoke<boolean>("agent_bib_guard_begin", { projectRoot: root })).then(
    (guarded) => { state.guarded = guarded; },
    () => {
      // Unguarded for this turn is worse than a turn that cannot start; the
      // end still settles whatever a half-begun turn left in its journal.
      state.guarded = true;
    },
  );
  return state.settling;
}

/**
 * The turn of `threadId` ended. When it was the project's last live turn,
 * put back what the Agent changed itself and open the review for it.
 */
export function endBibTurn(root: string, threadId: string): Promise<unknown> {
  const project = projects.get(root);
  if (!project?.running.delete(threadId)) return project?.settling ?? Promise.resolve();
  if (project.running.size > 0) return project.settling;
  project.settling = project.settling.then(async () => {
    if (!project.guarded) return;
    const held = await invoke<HeldBibliography[]>("agent_bib_guard_end", { projectRoot: root });
    showBibReview(root, held);
  }).catch((reason: unknown) => {
    // The writer has to know a bibliography may still hold the Agent's text.
    showError(i18n._(msg`Lattice could not check this turn's bibliography changes: ${toMessage(reason)}`));
  });
  return project.settling;
}

/** What the project's earlier turns left held, for when the project opens. */
export async function loadHeldBibliographies(root: string): Promise<void> {
  const held = await invoke<HeldBibliography[]>("agent_bib_guard_pending", { projectRoot: root });
  if (held.length) showBibReview(root, held);
}

/** The writer accepted or discarded the change to `path`. */
export async function resolveHeldBibliography(root: string, path: string): Promise<HeldBibliography[]> {
  const held = await invoke<HeldBibliography[]>("agent_bib_guard_resolve", { projectRoot: root, path });
  showBibReview(root, held);
  return held;
}

/**
 * The paths of a checkpoint that may enter the sync queue. A turn still
 * running has not been put back yet, and a turn just ended waits for its
 * put-back: a bibliography the Agent changed on its own never syncs as it
 * left it.
 */
export async function pathsToSync(root: string, paths: readonly string[]): Promise<string[]> {
  const project = projects.get(root);
  if (!project) return [...paths];
  await project.settling;
  const heldPaths = new Set((review?.root === root ? review.held : []).map((item) => item.path));
  const open = project.guarded && project.running.size > 0;
  return paths.filter((path) => !(open && /\.bib$/i.test(path)) && !heldPaths.has(path));
}
