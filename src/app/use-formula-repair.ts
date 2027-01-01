/**
 * Formulas an earlier converter wrote twice into a Paper's full text ("KK $K$"),
 * put right on this computer: unasked for untouched Papers when a project opens,
 * and from a Paper's menu for one the writer changed or annotated.
 */
import { useCallback, useEffect } from "react";
import { invoke } from "@tauri-apps/api/core";
import { toMessage } from "../app-utils";
import type { EditorComment } from "../editor/comments/editor-comment-data";
import type { PaperSummary } from "../app-types";
import { showError } from "./notify";
import type { useEditorComments } from "./use-editor-comments";
import type { OpenDocuments } from "./use-open-documents";

type FormulaAnchor = Pick<EditorComment, "id" | "from" | "to" | "quote" | "prefix" | "suffix">;

export function useFormulaRepair(
  projectRoot: string | undefined,
  documents: Pick<OpenDocuments, "save" | "reloadPaper">,
  comments: Pick<ReturnType<typeof useEditorComments>, "stateRef" | "reanchorNotes">,
) {
  const { save, reloadPaper } = documents;
  const { stateRef, reanchorNotes } = comments;

  useEffect(() => {
    if (!projectRoot) return;
    let disposed = false;
    void (async () => {
      const ids = await invoke<string[]>("papers_awaiting_formula_repair");
      // One at a time: each one rewrites a whole Paper bundle.
      for (const arxivId of ids ?? []) {
        if (disposed) return;
        if (await invoke<boolean>("repair_paper_formulas_unasked", { arxivId })) await reloadPaper(arxivId);
      }
    })().catch(() => { /* Nothing was asked for; the next open finds what is left. */ });
    return () => { disposed = true; };
  }, [projectRoot, reloadPaper]);

  return useCallback(async (paper: PaperSummary) => {
    const { arxivId } = paper;
    try {
      // The repair reads the file on disk, so edits still in the buffer go there first.
      if (!(await save())) return;
      const moves = await invoke<FormulaAnchor[]>("fix_paper_formulas", {
        arxivId, comments: stateRef.current.annotations,
      });
      reanchorNotes(new Map(moves.map(({ id, ...anchor }) => [id, anchor])));
      await reloadPaper(arxivId);
    } catch (reason) {
      showError(toMessage(reason));
    }
  }, [reanchorNotes, reloadPaper, save, stateRef]);
}
