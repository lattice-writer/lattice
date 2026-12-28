/**
 * What every editor that draws tracked changes shares: which part of a change
 * is painted, which change the caret is on, and the change as its hover card
 * draws it. The colours and shape are `tracked-changes.css`.
 */
import { hueColor } from "../components/ui/collab-colors";
import "./tracked-changes.css";

/** A change's text apart from the spaces and line breaks at its ends, which stay bare; all of it when it is nothing else. */
export function changeWords(text: string): { lead: string; words: string; trail: string } {
  const start = text.length - text.trimStart().length;
  const end = text.trimEnd().length;
  return start < end
    ? { lead: text.slice(0, start), words: text.slice(start, end), trail: text.slice(end) }
    : { lead: "", words: text, trail: "" };
}

/** The changes the caret at `head` is on, counting either end; a removal stands at its one point. */
export function currentChanges(spans: readonly { id: string; from: number; to: number }[], head: number): Set<string> {
  return new Set(spans.filter((span) => span.from <= head && head <= span.to).map((span) => span.id));
}

/** The author's colour; the accent for the writer's own changes. */
export const changeDot = (change: { own?: boolean; hue: number }): string =>
  // eslint-disable-next-line lingui/no-unlocalized-strings -- a CSS value
  change.own ? "var(--accent)" : hueColor(change.hue);
