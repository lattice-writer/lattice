/**
 * Overleaf's suggestions on the file, as the page paints them with their cards' Accept and Reject
 * (`md:overleaf`, `markdown_host.rs`), as the canvas hands them to the visual editor
 * (`markdownVisualChanges`, `overleafTrackChangeActions` in `document-canvas.tsx`).
 *
 * The same message carries the writer's own tracked changes (review mode) under `local`, positioned
 * in the file; their ids are the page's own (`local:…`), so they never meet Overleaf's.
 */
import { useMemo } from "react";
import { t as tGlobal } from "@lingui/core/macro";
import type { TrackedChangeTooltipActions } from "../../../src/overleaf/overleaf-editor-extensions";
import type { TrackedChange } from "../../../src/overleaf/overleaf-realtime-model";
import type { LocalChange, LocalReview } from "../../../src/editor/markdown/engine/local-changes";
import { host } from "../shared/host";
import { localId } from "../../../src/editor/markdown/engine/local-changes";

/** What the owner sends of Overleaf's suggestions (`md:overleaf`). */
export type MarkdownOverleaf = {
  changes: TrackedChange[]; authors: [string, string][]; canAct: boolean;
  local?: { changes: LocalChange[]; version: number; hash: number } | null;
};
export const NO_OVERLEAF: MarkdownOverleaf = { changes: [], authors: [], canAct: false };
/** The editor's suggestions when the file has none, one array so typing keeps it. */
const NO_CHANGES: TrackedChange[] = [];

/** The suggestions in the body the editor renders, from `start` on, and their cards' actions. */
export function useOverleafChanges(overleaf: MarkdownOverleaf, start: number, source: string) {
  // Suggestions within the body the editor renders, moved past the front
  // matter it never shows (`markdownVisualChanges`). Keyed on the front
  // matter's end, not the text: a new array on every keystroke reconfigures
  // the editor mid-typing and splits its undo group. One past the text's end
  // needs no check here, since the editor drops those itself.
  const overleafChanges = useMemo(() => {
    if (overleaf.changes.length === 0) return NO_CHANGES;
    return overleaf.changes.flatMap((change) => (
      change.position < start ? [] : [{ ...change, position: change.position - start }]
    ));
  }, [overleaf.changes, start]);
  const overleafTrackChangeActions = useMemo((): TrackedChangeTooltipActions => ({
    authorName: (userId) => overleaf.authors.find(([id]) => id === userId)?.[1] ?? tGlobal`Unknown`,
    canAct: () => overleaf.canAct,
    onAccept: (change) => host().post("md:overleaf-accept", { id: change.id }),
    onReject: (change) => host().post("md:overleaf-reject", { id: change.id }),
  }), [overleaf]);
  const prefix = source.slice(0, start);
  const { local } = overleaf;
  const localReview = useMemo((): LocalReview | undefined => local ? {
    prefix,
    ...local,
    onDecide: (version, indices, accept) => {
      host().post(accept ? "md:overleaf-accept" : "md:overleaf-reject", { id: localId(version, indices) });
    },
  } : undefined, [local, prefix]);
  return { overleafChanges, overleafTrackChangeActions, localReview };
}
