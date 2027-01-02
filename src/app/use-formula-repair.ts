/**
 * Formulas an earlier converter wrote twice into a Paper's full text ("π 0 \pi_{0}"),
 * put right on this computer when a project opens, for the Papers the writer
 * has neither changed nor annotated.
 */
import { useEffect, type RefObject } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { EditorComment } from "../editor/comments/editor-comment-data";
import { paperDocumentPath, rewritingPaper } from "./paper-documents";
import type { OpenDocuments } from "./use-open-documents";

export function useFormulaRepair(
  projectRoot: string | undefined,
  documents: Pick<OpenDocuments, "holdsPaperEdits" | "reloadPaper">,
  notes: RefObject<{ annotations: readonly EditorComment[] }>,
) {
  const { holdsPaperEdits, reloadPaper } = documents;
  useEffect(() => {
    if (!projectRoot) return;
    let disposed = false;
    // A note not yet saved is the writer's too.
    const annotated = (arxivId: string) => {
      const path = paperDocumentPath(arxivId, "fulltext").toLowerCase();
      return notes.current.annotations.some((note) => note.path.replace(/^\.\//, "").toLowerCase() === path);
    };
    void (async () => {
      const ids = await invoke<string[]>("papers_awaiting_formula_repair", { projectRoot });
      // One at a time: each one reads a whole Paper.
      for (const arxivId of ids ?? []) {
        if (disposed) return;
        if (holdsPaperEdits(arxivId) || annotated(arxivId)) continue;
        // One Paper that cannot be written does not keep the others waiting.
        await rewritingPaper(arxivId, invoke<boolean>("repair_paper_formulas_unasked", { arxivId, projectRoot }))
          .then((repaired) => (repaired && !disposed ? reloadPaper(arxivId) : undefined))
          .catch(() => {});
      }
    })().catch(() => { /* Nothing was asked for; the next open finds what is left. */ });
    return () => { disposed = true; };
  }, [projectRoot, holdsPaperEdits, reloadPaper, notes]);
}
