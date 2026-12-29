/**
 * A citation's hover card as every web editor draws it: the LaTeX source and
 * Visual mode (latex-hover-cards.ts) and the visual Markdown page
 * (paper-card.tsx). The native app's source editor and PDF draw the same face
 * from `gpui/crates/lattice-editor/src/latex/citation_face.rs`; a change to
 * what a card says goes to both.
 */
import { msg } from "@lingui/core/macro";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import type { PaperSummary } from "../app-types";
import { comboText } from "../app/key-combos";
import { buttonClassName } from "../components/ui/button-styles";
import { i18n } from "../i18n";
import { paperBylineAuthors, paperSourceLabel } from "../papers/paper-identity";
import { citationHealthParts, citationHealthTitle } from "../project/citation-health";
import { element } from "./dom-utils";

/** How long the pointer rests on a citation before its card opens, here and natively. */
export const CITATION_HOVER_MS = 150;

const SVG_NS = "http://www.w3.org/2000/svg";

/** A 12px Lucide glyph for a fact: a check, or a warning triangle. */
export function factIcon(paths: string[]): SVGSVGElement {
  const icon = document.createElementNS(SVG_NS, "svg");
  icon.setAttribute("viewBox", "0 0 24 24");
  icon.setAttribute("aria-hidden", "true");
  for (const d of paths) {
    const path = document.createElementNS(SVG_NS, "path");
    path.setAttribute("d", d);
    icon.append(path);
  }
  return icon;
}

export const WARNING_ICON = ["m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3", "M12 9v4", "M12 17h.01"];

/** A badge whose words give way to an ellipsis (a DOI can be long); its title keeps them whole. */
function fact(text: string, tone?: "success" | "warning"): HTMLSpanElement {
  const badge = element("span", "citation-card-fact");
  badge.classList.add("ui-badge");
  badge.dataset.slot = "badge";
  badge.dataset.tone = tone ?? "neutral";
  badge.append(element("span", "", text));
  badge.title = text;
  return badge;
}

/**
 * Crossref's word on the entry, from the library paper cited by this key:
 * a correction or retraction as a warning, a lookup that found none as
 * verified. Nothing when the paper was never checked or Crossref was down.
 */
function healthFact(paper: PaperSummary | undefined): HTMLSpanElement | null {
  const health = paper?.citationHealth;
  const title = citationHealthTitle(health);
  const warning = citationHealthParts(health);
  let badge: HTMLSpanElement | null = null;
  if (warning) {
    badge = fact(warning.kind, "warning");
    badge.prepend(factIcon(WARNING_ICON));
  } else if (health?.kind === "unknown") {
    badge = fact(i18n._(msg`Verified by Crossref`), "success");
    badge.prepend(factIcon(["M20 6 9 17l-5-5"]));
  }
  if (badge && title) badge.title = title;
  return badge;
}

export type CardAction = { label: string; run: (button: HTMLButtonElement) => void | Promise<void>; lead?: boolean };

function cardButton(action: CardAction, keyboard: boolean): HTMLButtonElement {
  const button = element("button", buttonClassName({ variant: action.lead ? "tinted" : "ghost", size: "compact" }), action.label);
  button.type = "button";
  // Opened from the keyboard, the lead action holds focus, so Return runs it.
  if (action.lead && keyboard) button.append(element("kbd", "", comboText({ key: "Enter" })));
  button.addEventListener("click", () => void action.run(button));
  return button;
}

/** A card's actions on their hairline, in the order given. */
export function citationActionBar(actions: (CardAction | undefined)[], keyboard = false): HTMLDivElement {
  const bar = element("div", "citation-card-actions");
  bar.append(...actions.filter((action) => action !== undefined).map((action) => cardButton(action, keyboard)));
  return bar;
}

export const openPaperAction = (run: () => void): CardAction => ({ label: i18n._(msg`Open paper`), lead: true, run });

export const gotoEntryAction = (run: () => void): CardAction => ({ label: i18n._(msg`Go to entry`), run });

/** Copy the key; the card stays, and says so in the button for a moment. */
export function copyKeyAction(key: string): CardAction {
  const label = i18n._(msg`Copy key`);
  return {
    label,
    run: async (button) => {
      if (!await writeText(key).then(() => true, () => false)) return;
      button.textContent = i18n._(msg`Copied`);
      setTimeout(() => { button.textContent = label; }, 1600);
    },
  };
}

/** What a card says of the cited paper. */
export type CitationFace = {
  key?: string | null;
  title: string;
  authors: string;
  venue: string;
  year: string;
  /** Where the entry came from, for its arXiv id, DOI or site badge. */
  source: { arxivId?: string; doi?: string; url?: string };
  /** The library's paper, when it lists one: Crossref's word on it and whether its full text is here. */
  paper?: PaperSummary;
};

/** Han, kana and Hangul have no italic; a venue written in them stays upright. */
const NO_ITALIC = /[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}\p{Script=Hangul}]/u;

/**
 * Append the face to `dom`: the key, the entry as a reference list sets it
 * (serif title, authors, italic venue and year), what is known about it
 * (Crossref health, its arXiv id or DOI) and whether the library has its
 * full text. The title runs `onTitle`, when there is something for it to open.
 */
export function fillCitationFace(dom: HTMLElement, face: CitationFace, onTitle?: () => void): void {
  const heading = face.title || face.key || "";
  dom.setAttribute("role", "group");
  dom.setAttribute("aria-label", heading);
  if (face.title && face.key) dom.append(element("span", "citation-card-key", face.key));
  let title: HTMLElement;
  if (onTitle) {
    const button = element("button", "citation-card-title", heading);
    button.type = "button";
    button.addEventListener("click", onTitle);
    title = button;
  } else title = element("strong", "citation-card-title", heading);
  title.title = heading;
  dom.append(title);
  const authors = paperBylineAuthors({ authors: face.authors });
  if (authors) dom.append(element("span", "citation-card-authors", authors));
  // No-break spaces keep the year with the venue's last word when the line wraps.
  const publication = [face.venue, face.year].filter(Boolean).join(",\u00a0");
  if (publication) {
    const venue = element("em", "citation-card-venue", publication);
    venue.title = publication;
    venue.classList.toggle("is-upright", NO_ITALIC.test(publication));
    dom.append(venue);
  }

  const facts = element("div", "citation-card-facts");
  const health = healthFact(face.paper);
  if (health) facts.append(health);
  const source = paperSourceLabel({ arxivId: face.source.arxivId ?? "", doi: face.source.doi, url: face.source.url });
  if (source) facts.append(fact(source));
  dom.append(facts);
  if (face.paper) {
    dom.append(element("span", "citation-card-status", face.paper.hasFullText
      ? i18n._(msg`Full text in Papers`)
      : i18n._(msg`No full text`)));
  }
}
