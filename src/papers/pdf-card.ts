/**
 * What a PDF added from a file shows as its card in Add papers. The host
 * looks at the file (`inspect_local_pdf`) and says which citation it would be
 * added under; this reads that answer, with the library as it is now, into
 * the card's state and byline. The card never names the file's folder.
 */
import { t } from "@lingui/core/macro";
import type { PaperSummary } from "../app-types";
import { bylineOf, findInLibrary } from "./paper-add";
import { bibTextToPlain } from "./bib-document";
import { paperShortAuthors } from "./paper-identity";
import type { ResolvedCitationDraft } from "./bib-entry-dialog";

/** What `inspect_local_pdf` answers. */
export type LocalPdfCard = {
  /** Adds the PDF this describes; the host keeps the file's path. */
  probeId: string;
  fileName: string;
  title: string;
  authors: string;
  year: string;
  found: "arxiv" | "doi" | "github" | "title" | "ownInfo";
  foundValue?: string;
  /** Where a repository cites the paper: CITATION.cff or README. */
  foundOrigin?: string;
  /** Several records match the title; the writer chooses one. */
  candidates: ResolvedCitationDraft[];
  existingKey?: string;
  sameFile: boolean;
  scanned: boolean;
  localOnly: boolean;
  lookupError?: string;
};

/** The card's state: addable, already held, or waiting for a choice of record. */
export type PdfCardRow = {
  state: "new" | "duplicate" | "choose";
  title: string;
  byline: string;
  existing?: PaperSummary;
  candidates?: ResolvedCitationDraft[];
  /** The candidate chosen, which the add sends. */
  candidate?: number;
};

/** How the citation was found, as the card says it. */
export function pdfFoundBy(card: Pick<LocalPdfCard, "found" | "foundValue" | "foundOrigin">): string {
  switch (card.found) {
    case "arxiv": return t`Found by the arXiv number in the PDF`;
    case "doi": return t`Found by the DOI in the PDF`;
    case "github": {
      const repository = card.foundValue ?? "";
      const origin = card.foundOrigin ?? "";
      return t`Cited as ${repository} cites it in its ${origin}`;
    }
    case "title": return t`Found by the PDF’s title`;
    case "ownInfo": return t`Local only · no public record`;
  }
}

function authorsOf(authors: string): string {
  return bibTextToPlain(paperShortAuthors({ authors }) ?? "");
}

/** The card for `card`, given the library and the record chosen from several (an index of `card.candidates`). */
export function pdfCardRow(card: LocalPdfCard, library: readonly PaperSummary[], chosen?: number): PdfCardRow {
  const held = (key: string | undefined) => (key ? findInLibrary(library, { key }) : undefined);
  const duplicate = (paper: PaperSummary): PdfCardRow => ({
    state: "duplicate",
    existing: paper,
    title: paper.title,
    byline: bylineOf([paperShortAuthors(paper), paper.year]),
  });
  const same = card.sameFile ? held(card.existingKey) : undefined;
  if (same) return duplicate(same);
  const pick = chosen === undefined ? undefined : card.candidates[chosen];
  if (card.candidates.length && !pick) {
    return {
      state: "choose",
      title: card.title,
      byline: card.candidates.length === 1 ? t`One record matches` : t`${card.candidates.length} records match`,
      candidates: card.candidates,
    };
  }
  const inPapers = held(card.existingKey);
  if (inPapers?.hasLocalPdf) return duplicate(inPapers);
  const title = pick?.title ?? card.title;
  const who = authorsOf(pick?.author ?? card.authors);
  const year = pick?.year ?? card.year;
  const incomplete = card.localOnly && (!who || !year);
  return {
    state: "new",
    title,
    byline: bylineOf([
      who,
      year,
      pdfFoundBy(card),
      incomplete ? t`Incomplete details` : "",
      card.localOnly && card.lookupError ? t`The paper services could not be reached` : "",
      card.scanned ? t`No text layer, so only the PDF is kept` : "",
      inPapers ? t`Adds its PDF to the paper in Papers` : "",
    ]),
    candidates: card.candidates.length ? card.candidates : undefined,
    candidate: pick ? chosen : undefined,
  };
}
