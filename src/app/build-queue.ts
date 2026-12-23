/**
 * The one pass a build pipeline keeps queued behind the build that holds it.
 * Every request made meanwhile folds into it: one more pass covers them all.
 */
import type { ExactDocument } from "./build-pipeline-inputs";

/**
 * A build asked for while another runs; `force: null` means no ordinary pass is
 * queued. Each of `exact` is a pass of its own: no other request joins it or changes it.
 */
export type QueuedBuild = {
  force: boolean | null; sound: boolean; bringForward: boolean; consumeAgentAssociations: boolean; clean: boolean; unattended: boolean; exact: readonly ExactDocument[];
};
export const IDLE_QUEUE: QueuedBuild = {
  force: null, sound: false, bringForward: false, consumeAgentAssociations: false, clean: false, unattended: false, exact: [],
};

/** The exact document that has waited longest, taken off the queue. */
export function takeExact(queue: QueuedBuild): ExactDocument | null {
  const [next, ...rest] = queue.exact;
  queue.exact = rest;
  return next ?? null;
}

/** Fold a request into the queued pass; any request asking for something gets it. */
export function enqueueBuild(
  queue: QueuedBuild,
  force: boolean,
  options: { sound?: boolean; bringForward?: boolean; consumeAgentAssociations?: boolean; clean?: boolean; unattended?: boolean; document?: ExactDocument } | undefined,
) {
  if (options?.document) {
    const { projectRoot, path } = options.document;
    // Replaced, never pushed to: IDLE_QUEUE's list is shared by every reset.
    queue.exact = [...queue.exact.filter((other) => other.projectRoot !== projectRoot || other.path !== path), options.document];
    return;
  }
  // Unattended only while every request folded in is: one the writer made is still theirs.
  queue.unattended = (queue.force === null || queue.unattended) && options?.unattended === true;
  queue.force = (queue.force ?? false) || force;
  queue.sound ||= options?.sound === true;
  queue.bringForward ||= options?.bringForward === true;
  queue.consumeAgentAssociations ||= options?.consumeAgentAssociations === true;
  // Cleaning waits for the running pass: never delete files out from under it.
  queue.clean ||= options?.clean === true;
}
