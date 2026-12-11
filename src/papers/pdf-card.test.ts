import { beforeAll, describe, expect, it } from "vitest";
import type { PaperSummary } from "../app-types";
import { activateAppLocale } from "../i18n";
import { pdfCardRow, type LocalPdfCard } from "./pdf-card";

// The captain's example: Qwen-SVG's tech report, whose first page names its
// GitHub repository, so its citation is the one that repository's README gives.
const qwenSvg: LocalPdfCard = {
  probeId: "probe-1",
  fileName: "Qwen-SVG-tech-report.pdf",
  title: "Qwen-SVG: Unified Vision-Language-Audio Generation via Pure Code Representation",
  authors: "Zhang, Jie and Li, Wei",
  year: "2026",
  found: "github",
  foundValue: "QwenLM/Qwen-SVG",
  foundOrigin: "README",
  candidates: [],
  sameFile: false,
  scanned: false,
  localOnly: false,
};

const held: PaperSummary = {
  arxivId: "local-1a2b",
  title: qwenSvg.title,
  authors: "Zhang, Jie and Li, Wei",
  year: "2026",
  citationKey: "QwenSVG",
  hasFullText: true,
  hasBlog: false,
  hasLocalPdf: true,
};

beforeAll(() => activateAppLocale("en"));

describe("a PDF file's card", () => {
  it("says the citation is the repository's own, and which file of it said so", () => {
    expect(pdfCardRow(qwenSvg, [])).toMatchObject({
      state: "new",
      title: qwenSvg.title,
      byline: "Zhang and Li, 2026, Cited as QwenLM/Qwen-SVG cites it in its README",
    });
  });

  it("marks a paper nothing public records as local only, and says what its own details lack", () => {
    const card: LocalPdfCard = { ...qwenSvg, found: "ownInfo", foundValue: undefined, foundOrigin: undefined, authors: "", year: "", localOnly: true, title: "Field notes" };
    expect(pdfCardRow(card, [])).toMatchObject({
      state: "new",
      title: "Field notes",
      byline: "Local only · no public record, Incomplete details",
    });
  });

  it("says when the paper services could not be reached, and when a scan has no text to keep", () => {
    const card: LocalPdfCard = { ...qwenSvg, found: "ownInfo", localOnly: true, lookupError: "network", scanned: true };
    expect(pdfCardRow(card, []).byline).toBe(
      "Zhang and Li, 2026, Local only · no public record, The paper services could not be reached, No text layer, so only the PDF is kept",
    );
  });

  it("shows the very same file as already in Papers, with the library's own title", () => {
    const row = pdfCardRow({ ...qwenSvg, sameFile: true, existingKey: "QwenSVG", title: "Another title" }, [held]);
    expect(row).toMatchObject({ state: "duplicate", title: qwenSvg.title, existing: held });
  });

  it("shows a paper Papers holds with its own PDF as already there, but joins a PDF to one without", () => {
    expect(pdfCardRow({ ...qwenSvg, existingKey: "QwenSVG" }, [held]).state).toBe("duplicate");
    const bare = { ...held, hasLocalPdf: false };
    expect(pdfCardRow({ ...qwenSvg, existingKey: "QwenSVG" }, [bare])).toMatchObject({
      state: "new",
      byline: "Zhang and Li, 2026, Cited as QwenLM/Qwen-SVG cites it in its README, Adds its PDF to the paper in Papers",
    });
  });

  it("waits for a choice among several records, then shows the chosen one's details", () => {
    const records = [
      { title: "Qwen-SVG", author: "Zhang, Jie", year: "2025" },
      { title: "Qwen SVG report", author: "Li, Wei and Wu, Xi", year: "2026" },
    ].map((fields) => ({ ...fields, bibtex: "@misc{x}" })) as unknown as LocalPdfCard["candidates"];
    const card: LocalPdfCard = { ...qwenSvg, found: "title", candidates: records };
    expect(pdfCardRow(card, [])).toMatchObject({ state: "choose", byline: "2 records match", candidates: records });
    expect(pdfCardRow(card, [], 1)).toMatchObject({
      state: "new",
      title: "Qwen SVG report",
      candidate: 1,
      byline: "Li and Wu, 2026, Found by the PDF’s title",
    });
  });
});
