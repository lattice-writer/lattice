/**
 * Formulas an earlier converter wrote twice into a Paper's full text ("π 0 \pi_{0}"),
 * put right on this computer: unasked for untouched Papers when a project opens,
 * and from a Paper's menu for one the writer changed or annotated.
 */
import { useCallback, useEffect, useLayoutEffect, useRef } from "react";
import { invoke } from "@tauri-apps/api/core";
import { toMessage } from "../app-utils";
import type { EditorComment } from "../editor/comments/editor-comment-data";
import type { PaperSummary } from "../app-types";
import { showError } from "./notify";
import { paperDocumentPath } from "./paper-documents";
import type { useEditorComments } from "./use-editor-comments";
import type { OpenDocuments } from "./use-open-documents";

type FormulaAnchor = Pick<EditorComment, "id" | "from" | "to" | "quote" | "prefix" | "suffix">;

export function useFormulaRepair(
  projectRoot: string | undefined,
  documents: Pick<OpenDocuments, "settlePaper" | "holdsPaperEdits" | "reloadPaper">,
  comments: Pick<ReturnType<typeof useEditorComments>, "stateRef" | "loadedRef" | "settleAnnotations" | "commit" | "reanchorNotes">,
) {
  const { settlePaper, holdsPaperEdits, reloadPaper } = documents;
  const { stateRef, loadedRef, settleAnnotations, commit, reanchorNotes } = comments;
  const rootRef = useRef(projectRoot);
  useLayoutEffect(() => { rootRef.current = projectRoot; }, [projectRoot]);

  useEffect(() => {
    if (!projectRoot) return;
    let disposed = false;
    // A note not yet saved is the writer's too.
    const annotated = (arxivId: string) => {
      const path = paperDocumentPath(arxivId, "fulltext").toLowerCase();
      return stateRef.current.annotations.some((note) => note.path.replace(/^\.\//, "").toLowerCase() === path);
    };
    void (async () => {
      const ids = await invoke<string[]>("papers_awaiting_formula_repair", { projectRoot });
      // One at a time: each one reads a whole Paper.
      for (const arxivId of ids ?? []) {
        if (disposed) return;
        if (holdsPaperEdits(arxivId) || annotated(arxivId)) continue;
        // One Paper that cannot be written does not keep the others waiting.
        await invoke<boolean>("repair_paper_formulas_unasked", { arxivId, projectRoot })
          .then((repaired) => (repaired && !disposed ? reloadPaper(arxivId) : undefined))
          .catch(() => {});
      }
    })().catch(() => { /* Nothing was asked for; the next open finds what is left. */ });
    return () => { disposed = true; };
  }, [projectRoot, holdsPaperEdits, reloadPaper, stateRef]);

  const fix = useCallback(async ({ arxivId }: PaperSummary) => {
    const root = rootRef.current;
    if (!root) return;
    // The repair moves the stored notes, so the ones held here must have been
    // read; `commit` says why they were not.
    if (loadedRef.current?.error !== null) {
      commit((current) => current);
      return;
    }
    // It reads the files on disk, so edits still in a buffer and notes still
    // being saved get there first.
    if (!(await settlePaper(arxivId)) || !(await settleAnnotations()) || rootRef.current !== root) return;
    const moves = await invoke<FormulaAnchor[]>("fix_paper_formulas", { arxivId, projectRoot: root });
    if (rootRef.current !== root) return;
    reanchorNotes(new Map(moves.map(({ id, ...anchor }) => [id, anchor])));
    await reloadPaper(arxivId);
  }, [commit, loadedRef, reanchorNotes, reloadPaper, settleAnnotations, settlePaper]);
  return useCallback(
    (paper: PaperSummary) => fix(paper).catch((reason: unknown) => showError(toMessage(reason))),
    [fix],
  );
}
