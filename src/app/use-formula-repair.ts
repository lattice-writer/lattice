/**
 * Formulas an earlier converter wrote twice into a Paper's full text ("π 0 \pi_{0}"),
 * put right on this computer when a project opens, for the Papers the writer
 * has neither changed nor annotated.
 */
import { useEffect, useRef, type RefObject } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { EditorComment } from "../editor/comments/editor-comment-data";
import { paperDocumentPath, rewritingPaper } from "./paper-documents";
import type { OpenDocuments } from "./use-open-documents";

export function useFormulaRepair(
  projectRoot: string | undefined,
  documents: Pick<OpenDocuments, "holdsPaper" | "paper" | "file">,
  notes: RefObject<{ annotations: readonly EditorComment[] }>,
) {
  const { holdsPaper, file } = documents;
  const shown = documents.paper?.arxivId;
  const resume = useRef(() => {});
  useEffect(() => {
    if (!projectRoot) return;
    let disposed = false;
    let running = false;
    let again = false;
    let waiting: string[] = [];
    // A note not yet saved is the writer's too.
    const annotated = (arxivId: string) => {
      const path = paperDocumentPath(arxivId, "fulltext").toLowerCase();
      return notes.current.annotations.some((note) => note.path.replace(/^\.\//, "").toLowerCase() === path);
    };
    // One at a time: each one reads a whole Paper. A Paper the writer holds
    // waits until they leave it.
    const repair = async () => {
      again = true;
      if (running) return;
      running = true;
      while (again) {
        again = false;
        for (const arxivId of [...waiting]) {
          const held = await holdsPaper(arxivId);
          if (disposed) return;
          if (held || annotated(arxivId)) continue;
          waiting = waiting.filter((id) => id !== arxivId);
          // One Paper that cannot be written does not keep the others waiting.
          await rewritingPaper(
            projectRoot, arxivId, invoke<boolean>("repair_paper_formulas_unasked", { arxivId, projectRoot }),
          ).catch(() => {});
        }
      }
      running = false;
    };
    resume.current = () => void repair();
    void (async () => {
      waiting = await invoke<string[]>("papers_awaiting_formula_repair", { projectRoot }) ?? [];
      await repair();
    })().catch(() => { /* Nothing was asked for; the next open finds what is left. */ });
    return () => { disposed = true; };
  }, [projectRoot, holdsPaper, notes]);
  useEffect(() => resume.current(), [shown, file]);
}
