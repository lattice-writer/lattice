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
 * interface language. One made with changes left unmarked says which.
 */
import { useEffect, useReducer, useSyncExternalStore } from "react";
import { invoke } from "@tauri-apps/api/core";
import { hostErrorMessage } from "../app-utils";
import { pdfBytesToObjectUrl } from "../pdf/pdf-bytes";
import { useEngineChoices } from "../build/document-engine";
import { reviewMode } from "./review-mode-store";

/** How long after a build or an accept the marked PDF waits, in case another follows. */
export const MARKED_PDF_DELAY_MS = 600;

export type MarkedPdf = Readonly<{
  /** The marked PDF, while it is asked for and one has been made. */
  url: string | null;
  building: boolean;
  /** Why the latest one could not be made. */
  error: string | null;
  /** What the one shown leaves unmarked: maths, figures and citations, or some changes. */
  gap: MarkGap | null;
}>;

export type MarkGap = "plainer" | "some-changes";

/** The host's last byte after the PDF (`MarkGap` in latex/changes/review.rs). */
const GAPS: readonly (MarkGap | null)[] = [null, "plainer", "some-changes"];

const NONE: MarkedPdf = { url: null, building: false, error: null, gap: null };

type Shown = MarkedPdf & { root: string };
type ShownAction = { kind: "reset"; root: string } | { kind: "building" } | { kind: "built"; url: string; gap: MarkGap | null; root: string } | { kind: "failed"; error: string };

function shownReducer(current: Shown, action: ShownAction): Shown {
  switch (action.kind) {
    case "reset": return current.url || current.building || current.error || current.root !== action.root ? { ...NONE, root: action.root } : current;
    case "building": return { ...current, building: true };
    case "built": return { url: action.url, building: false, error: null, gap: action.gap, root: action.root };
    case "failed": return { ...current, url: null, building: false, error: action.error, gap: null };
  }
}

/** `paper`: the main document, whose PDF is marked; unknown, any engine change may be its own. */
export function useMarkedPdf(projectRoot: string, pdfUrl: string | null, paper: string | undefined): MarkedPdf {
  // The base revision while a marked PDF is wanted, else null: a number, so
  // the store's other changes (its project read at startup) do not render the panel.
  const revision = useSyncExternalStore(reviewMode.subscribe, () => {
    const { root, active, marked, revision } = reviewMode.get();
    return active && marked && root === projectRoot ? revision : null;
  });
  const wanted = revision !== null;
  // Whether the paper's PDF is held back by an engine change, as last answered.
  // Heard of through a subscription: the panel renders at startup, where a
  // store hook would count against the budget each time.
  type Answer = { root: string; held: boolean; checked: boolean };
  const [answer, setAnswer] = useReducer(
    // `null`: a choice was just made, which may be the paper's own.
    (now: Answer | null, next: Answer | null) => next ?? (now && { ...now, checked: false }),
    null,
  );
  const held = answer?.root === projectRoot && answer.held;
  const checked = answer?.root === projectRoot && answer.checked;
  useEffect(() => {
    if (!wanted) return;
    let live = true;
    let asked = 0;
    const ask = () => {
      asked += 1;
      const mine = asked;
      void invoke<boolean>("main_pdf_awaits_rebuild", { projectRoot })
        // Unanswered, nothing says the marked PDF is this engine's.
        .catch(() => true)
        .then((awaits) => { if (live && mine === asked) setAnswer({ root: projectRoot, held: awaits, checked: true }); });
    };
    ask();
    const unsubscribe = useEngineChoices.subscribe(({ document }) => {
      // Another document's engine cannot hold the paper's PDF back, so it
      // stays up meanwhile rather than flash away and load again.
      if (!paper || document === paper) setAnswer(null);
      ask();
    });
    return () => { live = false; unsubscribe(); };
  }, [wanted, projectRoot, pdfUrl, paper]);
  const [shown, dispatch] = useReducer(shownReducer, { ...NONE, root: projectRoot });

  useEffect(() => {
    if (!wanted || held) {
      dispatch({ kind: "reset", root: projectRoot });
      return;
    }
    let cancelled = false;
    const timer = setTimeout(() => {
      dispatch({ kind: "building" });
      void (async () => {
        try {
          await reviewMode.flush();
          const bytes = await invoke<ArrayBuffer>("review_changes_pdf", { projectRoot });
          if (cancelled) return;
          const gap = GAPS[new Uint8Array(bytes, bytes.byteLength - 1)[0]] ?? null;
          const url = pdfBytesToObjectUrl(bytes.slice(0, -1));
          dispatch({ kind: "built", url, gap, root: projectRoot });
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
  }, [wanted, held, projectRoot, pdfUrl, revision]);

  // A marked PDF that is replaced or no longer shown gives its memory back.
  useEffect(() => {
    const url = shown.url;
    return () => {
      if (url) URL.revokeObjectURL(url);
    };
  }, [shown.url]);

  if (!wanted || !checked || held || shown.root !== projectRoot) return NONE;
  return { url: shown.url, building: shown.building, error: shown.error, gap: shown.gap };
}
