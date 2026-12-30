import { useEffect } from "react";
import { blockReanchor } from "../editor/comments/comment-anchor";
import { type EditorComment } from "../editor/comments/editor-comment-data";

/** Long enough that a path being typed is not saved letter by letter. */
const SETTLE_MS = 500;

/**
 * Save what each open note on a picture or a page quotes now, as the native
 * app does (`keep_block_quotes`), so the agent's tools and the panel name its
 * current source. `comments` are the ones on the file whose text is `source`.
 */
export function useBlockQuotes(
  source: string,
  comments: readonly EditorComment[],
  save: ((moves: ReadonlyMap<string, NonNullable<ReturnType<typeof blockReanchor>>>) => void) | undefined,
) {
  useEffect(() => {
    if (!save) return;
    const timer = window.setTimeout(() => {
      const moves = new Map(comments.flatMap((comment) => {
        const next = comment.resolved ? null : blockReanchor(source, comment);
        return next ? [[comment.id, next] as const] : [];
      }));
      if (moves.size) save(moves);
    }, SETTLE_MS);
    return () => window.clearTimeout(timer);
  }, [comments, save, source]);
}
