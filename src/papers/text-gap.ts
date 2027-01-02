import { t } from "@lingui/core/macro";
import { joinList } from "../i18n";

/** The pages of an added PDF the library has no full text of (lattice-core's `TextGap`). */
export type TextGap = { pages: number[]; pageCount: number; noText: boolean };

/** `[3, 4, 9]` as `3–4, 9`. */
function pageRanges(pages: number[]) {
  const ranges: [number, number][] = [];
  for (const page of pages) {
    const last = ranges.at(-1);
    if (last && last[1] + 1 === page) last[1] = page;
    else ranges.push([page, page]);
  }
  return joinList(ranges.map(([start, end]) => (start === end ? `${start}` : `${start}–${end}`)));
}

/** Its parameters name the catalog's placeholders, which the native app shares. */
function incompleteSentence(pages: string, count: number) {
  return t`Its full text is incomplete: pages ${pages} of ${count} could not be fully read.`;
}

export function textGapSentence({ pages, pageCount, noText }: TextGap) {
  if (noText) return t`It has no full text: the PDF has no readable text, so only the PDF is kept.`;
  return incompleteSentence(pageRanges(pages), pageCount);
}

/** `next` after `said`: Chinese takes no space after its full stop. */
export function joinSentences(said: string, next: string) {
  return said.endsWith("。") ? `${said}${next}` : `${said} ${next}`;
}
