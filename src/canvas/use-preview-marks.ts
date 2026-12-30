import { useMemo } from "react";
import type { EditorComment } from "../editor/comments/editor-comment-data";
import type { DocumentCanvasProps } from "./canvas-model";
import { rangesWithinPreview } from "./markdown-preview-sync";

// The preview may render a slice of the file and reads every mark against the
// text it was given, so cursors, tracked changes and comments are rebased here.
export function usePreviewMarks({ review, comments, start, end, lineOffset }: {
  review: DocumentCanvasProps["review"];
  comments: EditorComment[];
  start: number;
  end: number;
  lineOffset: number;
}) {
  const markdownVisualCursors = useMemo(
    () => review.overleafPresenceCursors
      .filter((cursor) => cursor.row >= lineOffset)
      .map((cursor) => ({ ...cursor, row: cursor.row - lineOffset })),
    [lineOffset, review.overleafPresenceCursors],
  );
  const markdownVisualChanges = useMemo(() => review.overleafChanges.flatMap((change) => {
    const changeEnd = change.deletion ? change.position : change.position + change.text.length;
    return change.position < start || changeEnd > end
      ? []
      : [{ ...change, position: change.position - start }];
  }), [end, start, review.overleafChanges]);
  const markdownVisualComments = useMemo(() => rangesWithinPreview(comments, start, end), [comments, end, start]);
  return { markdownVisualCursors, markdownVisualChanges, markdownVisualComments };
}
