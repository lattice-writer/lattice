/**
 * What Visual mode's selection toolbar (`src/canvas/visual-selection-toolbar.tsx`)
 * asks of the app, and the writer's highlighters, which the app keeps.
 *
 * Host to page:
 *   tex:highlighters  { meanings, last, custom }   the writer's highlighters (also `doc:open`'s)
 *   md:annotate-selection               the app's Annotate selection: open the note form on the selection
 * Page to host:
 *   tex:highlight     (request) { from, to, color } → { changes, anchor, head } | null   the pen's edit
 *                     over a UTF-16 range, for the page to make; a null colour takes the highlight off
 *   tex:highlight-meanings  { meanings }   the palette renamed a highlighter
 *   md:annotate       (request) { from, to, quote, body, intent, revise } → saved   a note on a UTF-16 range
 */
import type { HighlightEdit, VisualSelectionHost } from "../../../src/canvas/visual-selection-toolbar";
import { onHighlightRename, seedHighlightPrefs, type Prefs } from "../../../src/editor/latex/highlighters";
import { host } from "../shared/host";

/** `markDraft` keeps the passage a note is being written on marked. */
export function selectionHost(markDraft: VisualSelectionHost["markDraft"]): VisualSelectionHost {
  return {
    highlight: (from, to, color) => host().request<HighlightEdit | null>("tex:highlight", { from, to, color }),
    annotate: ({ intent, ...note }) => host().request<boolean>("md:annotate", { ...note, intent: intent ?? null }),
    markDraft,
    onAnnotateRequest: (open) => host().on("md:annotate-selection", open),
  };
}

/** Keeps the page's highlighters the app's own; returns what stops it. */
export function bridgeHighlighters(): (() => void)[] {
  return [
    host().on("tex:highlighters", (payload) => seedHighlightPrefs(payload as Prefs)),
    onHighlightRename((meanings) => host().post("tex:highlight-meanings", { meanings })),
  ];
}
