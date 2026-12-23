/**
 * The PDF with review mode's changes marked, for the PDF panel to show in
 * place of the paper's own while review mode is on, unless the writer asks
 * for the PDF without changes (the review bar's toggle).
 *
 * It is built after each build of the paper (a new `pdfUrl`: the sources it
 * reads have reached disk) and after each accept (a new base), a moment
 * later so a run of either is one build. A newer build stops the older one
 * in Lattice's host. The marked PDF on screen stays until the next one is
 * ready; when one cannot be made (latexdiff fails on a construct, or is not
 * installed) the paper's own PDF comes back with the reason, in the
 * interface language.
 */
import { useEffect, useReducer, useSyncExternalStore } from "react";
import { invoke } from "@tauri-apps/api/core";
import { hostErrorMessage } from "../app-utils";
import { pdfBytesToObjectUrl } from "../pdf/pdf-bytes";
import { engineKey, useEngineChoices } from "../build/document-engine";
import { reviewMode } from "./review-mode-store";

/** How long after a build or an accept the marked PDF waits, in case another follows. */
export const MARKED_PDF_DELAY_MS = 600;

export type MarkedPdf = Readonly<{
  /** The marked PDF, while it is asked for and one has been made. */
  url: string | null;
  building: boolean;
  /** Why the latest one could not be made. */
  error: string | null;
}>;

const NONE: MarkedPdf = { url: null, building: false, error: null };

type Shown = MarkedPdf & { root: string; engines: number };
type ShownAction = { kind: "reset"; root: string } | { kind: "building"; engines: number } | { kind: "built"; url: string; root: string; engines: number } | { kind: "failed"; error: string };

function shownReducer(current: Shown, action: ShownAction): Shown {
  switch (action.kind) {
    case "reset": return current.url || current.building || current.error || current.root !== action.root ? { ...NONE, root: action.root, engines: current.engines } : current;
    case "building": return { ...current, url: current.engines === action.engines ? current.url : null, building: true, engines: action.engines };
    case "built": return { url: action.url, building: false, error: null, root: action.root, engines: action.engines };
    case "failed": return { ...current, url: null, building: false, error: action.error };
  }
}

export function useMarkedPdf(projectRoot: string, pdfUrl: string | null, mainDocument: string | null): MarkedPdf {
  // The base revision while a marked PDF is wanted, else null: a number, so
  // the store's other changes (its project read at startup) do not render the panel.
  const revision = useSyncExternalStore(reviewMode.subscribe, () => {
    const { root, active, marked, revision } = reviewMode.get();
    return active && marked && root === projectRoot ? revision : null;
  });
  const wanted = revision !== null;
  // A marked PDF from before the main document's engine change may be another engine's.
  const engines = useEngineChoices((state) => state.changed[engineKey(projectRoot, mainDocument ?? "")] ?? 0);
  const [shown, dispatch] = useReducer(shownReducer, { ...NONE, root: projectRoot, engines });

  useEffect(() => {
    if (!wanted) {
      dispatch({ kind: "reset", root: projectRoot });
      return;
    }
    // After an engine change the backend refuses to mark until the paper is
    // built again, which is when its PDF is back.
    if (!pdfUrl && engines > 0) return;
    let cancelled = false;
    const timer = setTimeout(() => {
      dispatch({ kind: "building", engines });
      void (async () => {
        try {
          await reviewMode.flush();
          const bytes = await invoke<ArrayBuffer>("review_changes_pdf", { projectRoot });
          if (cancelled) return;
          const url = pdfBytesToObjectUrl(bytes);
          dispatch({ kind: "built", url, root: projectRoot, engines });
        } catch (reason) {
          // A newer build stopped this one; that build answers instead.
          if (!cancelled) dispatch({ kind: "failed", error: hostErrorMessage(reason) });
        }
      })();
    }, MARKED_PDF_DELAY_MS);
    return () => {
      cancelled = true;
      clearTimeout(timer);
    };
  }, [wanted, projectRoot, pdfUrl, revision, engines]);

  // A marked PDF that is replaced or no longer shown gives its memory back.
  useEffect(() => {
    const url = shown.url;
    return () => {
      if (url) URL.revokeObjectURL(url);
    };
  }, [shown.url]);

  if (!wanted || shown.root !== projectRoot || shown.engines !== engines) return NONE;
  return { url: shown.url, building: shown.building, error: shown.error };
}
