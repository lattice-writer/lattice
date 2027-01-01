/**
 * A saved paper's reading text in the Markdown island: what the page knows of
 * the paper, and what its selection actions and source links do with it.
 */
import type { MouseEvent } from "react";
import { host } from "../shared/host";
import { paperSourceCitation, type PaperSourceCitation } from "../../../src/papers/paper-source";
import type { usePaperPdf } from "../../../src/canvas/use-paper-pdf";
import type { PaperSummary } from "../../../src/app-types";

/**
 * A saved paper's reading text, as the Tauri canvas reads it
 * (`document-canvas.tsx`, `activePaper`): the visual editor in its reading
 * form, and over the full text (not the overview) its masthead, the title and
 * the whole author list at the top of the column.
 */
export type PaperReading = {
  title: string;
  /** The title as its entry writes it, when the heading draws its formulas. */
  titleSource?: string | null;
  authors: string | null;
  fullText: boolean;
  /** The paper's identity, when its reader can show its original PDF. */
  pdf: { arxivId: string; url: string | null; hasLocalPdf: boolean } | null;
  /** What names the paper's note (`paperNotePath`) and links it back to the paper. */
  note: { arxivId: string; citationKey: string | null; hasFullText: boolean };
};

/**
 * The paper as the reader's selection actions read it
 * (`paper-selection-actions.tsx`): its note's name, and its PDF for the
 * passage's source link.
 */
export function selectionPaper(paper: PaperReading): PaperSummary {
  return {
    arxivId: paper.note.arxivId,
    citationKey: paper.note.citationKey ?? undefined,
    title: paper.title,
    hasFullText: paper.note.hasFullText,
    hasBlog: false,
    url: paper.pdf?.url ?? undefined,
    hasLocalPdf: paper.pdf?.hasLocalPdf ?? false,
  };
}

/**
 * What the selection actions use of the reader's `usePaperPdf`: whether the
 * paper has a PDF, and where in it a passage of the full text is, which the
 * owner finds with PDFium (`md:locate-quote`).
 */
export function selectionPdf(paper: PaperReading): ReturnType<typeof usePaperPdf> {
  const pdf = {
    pdfSource: paper.pdf ? { key: paper.pdf.arxivId } : null,
    pdfView: null,
    locateQuote: (quote: string) => host().request<PaperSourceCitation | null>("md:locate-quote", { quote }),
  };
  return pdf as unknown as ReturnType<typeof usePaperPdf>;
}

/**
 * A plain click on a source link into this paper's own PDF (a page, its
 * quote's first and last words in the title) opens the PDF in the reader at
 * that page rather than the browser (`followPaperSourceLink`). Any other
 * link, a modified click, or a drag that selected text is left to the editor.
 */
export function followSourceLink(event: MouseEvent, paper: PaperReading | null) {
  if (!paper?.pdf || event.button !== 0 || event.metaKey || event.ctrlKey || event.altKey || event.shiftKey) return;
  if (window.getSelection()?.isCollapsed === false) return;
  const link = event.target instanceof Element ? event.target.closest<HTMLAnchorElement>("a[href]") : null;
  if (!link) return;
  const citation = paperSourceCitation({ ...paper.pdf, url: paper.pdf.url ?? undefined }, link.href, link.title);
  if (!citation) return;
  event.preventDefault();
  event.stopPropagation();
  host().post("md:paper-source", citation);
}
