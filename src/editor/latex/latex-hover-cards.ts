/** Hover cards for citation keys (also opened from the keyboard), `\ref` labels and `\includegraphics` paths, with a figure preview when one exists. */
import { closeCompletion, completionStatus } from "@codemirror/autocomplete";
import { Facet, StateEffect, StateField, type Extension } from "@codemirror/state";
import {
  closeHoverTooltips, EditorView, hoverTooltip, showTooltip, type Command, type Rect, type Tooltip,
} from "@codemirror/view";
import { msg } from "@lingui/core/macro";
import { comboKeys } from "../../app/key-combos";
import infinityLoaderUrl from "../../components/ui/infinity-loader.svg";
import { i18n } from "../../i18n";
import {
  CITATION_HOVER_MS, citationActionBar, copyKeyAction, factIcon, fillCitationFace, gotoEntryAction, openPaperAction,
  WARNING_ICON, type CardAction,
} from "../citation-card";
import { element } from "../dom-utils";
import { hoverAnchor } from "../hover-anchor";
import { citationUsesSection } from "./citation-card-uses";
import type { CitationReasonsApi } from "./citation-reason-editor";
import { compiledLabels } from "./compiled-labels";
import { coveredByVisual, imageSource, type LoadedImage } from "./latex-visual-switch";
import type { LatexEditorLiveData } from "./latex-editor";
import { citationHoverTarget, graphicsHoverTarget, referenceHoverTarget, resolveProjectPath } from "./latex-symbols";
import { visibleLatexSource } from "./latex-visible-source";
import { referenceKindLabel, type CitationInfo, type DefinitionTarget, type ReferenceInfo } from "./latex-text";
import { mathRegionAt } from "./math-region";
import { markPaper } from "../../lib/picture-ground";

function createHoverCard(className: string, view: EditorView, minWidth: number): HTMLDivElement {
  const dom = element("div", className);
  dom.style.maxWidth = `${Math.max(minWidth, view.dom.clientWidth - 16)}px`;
  return dom;
}

export function citationTooltipSpace(bounds: Rect): Rect {
  const inset = 8;
  return { left: bounds.left + inset, right: bounds.right - inset, top: bounds.top + inset, bottom: bounds.bottom - inset };
}

/**
 * A citation key's card: the key, the entry as a reference list sets it
 * (serif title, authors, italic venue and year), what is known about it
 * (Crossref health, uses in this paper, its arXiv id or DOI) and its actions.
 * `close` ends the card before an action leaves the editor.
 */
type CitationCardHost = {
  keyboard: boolean;
  close: () => void;
  onGotoDefinition?: (target: DefinitionTarget) => void;
  /** The key's span here, and the page its note names. */
  target: { from: number; to: number; page?: number };
  reasons?: CitationReasonsContext;
  /** One of several keys in a card: its uses in the paper are left out, so the card stays short. */
  compact?: boolean;
};

function citationCard(view: EditorView, citation: CitationInfo, data: LatexEditorLiveData, host: CitationCardHost): HTMLDivElement {
  const dom = createHoverCard("citation-hover-card", view, 160);
  fillCitationEntry(dom, view, citation, data, host);
  return dom;
}

/** A citation key's entry, its facts and actions, appended to `dom`. */
function fillCitationEntry(
  dom: HTMLElement,
  view: EditorView,
  citation: CitationInfo,
  data: LatexEditorLiveData,
  host: CitationCardHost,
): void {
  const { onOpenCitation } = data;
  const openPaper = onOpenCitation && data.canOpenCitation?.(citation.key)
    ? openPaperAction(() => { host.close(); onOpenCitation(citation.key, host.target.page); })
    : undefined;
  const { onGotoDefinition } = host;
  const gotoEntry = onGotoDefinition
    ? gotoEntryAction(() => { host.close(); onGotoDefinition({ kind: "citation", key: citation.key }); })
    : undefined;
  const paper = data.papers?.find((item) => item.citationKey?.toLocaleLowerCase() === citation.key.toLocaleLowerCase());
  // The title runs Open paper, or Go to entry when there is no paper to open.
  const titleAction = openPaper ?? gotoEntry;
  fillCitationFace(dom, {
    key: citation.key,
    title: citation.title,
    // The library's author field keeps BibTeX's braces, which mark a corporate author.
    authors: paper?.authors || citation.authors,
    venue: citation.venue,
    year: citation.year,
    source: { arxivId: citation.arxivId, doi: citation.doi, url: citation.url },
    paper,
  }, titleAction && (() => void titleAction.run(element("button", ""))));
  const { reasons } = host;
  const canOpen = Boolean(onOpenCitation && data.canOpenCitation?.(citation.key));
  if (!host.compact) dom.append(citationUsesSection(view, citation.key, {
    data,
    currentPath: reasons?.currentPath ?? "",
    reasons: reasons?.api,
    hovered: host.target,
    openPage: canOpen ? (page) => { host.close(); onOpenCitation?.(citation.key, page); } : undefined,
    jump: (use) => {
      host.close();
      if (use.from !== undefined && use.to !== undefined) {
        view.dispatch({ selection: { anchor: use.from, head: use.to }, scrollIntoView: true });
        view.focus();
      } else data.onOpenCitationUse?.(use.path, use.line);
    },
  }));

  const read = citationHoverTarget(visibleLatexSource(view.state.doc.toString()), host.target.from);
  const whyCited: CardAction | undefined = reasons && data.onSaveCitationReason && read
    ? {
      label: i18n._(msg`Why cited`),
      run: () => {
        host.close();
        reasons.api.edit(view, { from: host.target.from, to: host.target.to, key: citation.key });
      },
    }
    : undefined;
  dom.append(citationActionBar([openPaper, whyCited, gotoEntry, copyKeyAction(citation.key)], host.keyboard));
}

/**
 * The card for the keys of one citation command, as Visual mode shows it on
 * its chip: one section per key, in the order written, and a key with no
 * bibliography entry says so rather than leaving its section out. A single
 * key gets the full card the source shows.
 */
export function citationKeysCard(
  view: EditorView,
  keys: readonly { key: string; from: number; to: number; page?: number }[],
  data: LatexEditorLiveData,
  host: { close: () => void; onGotoDefinition?: (target: DefinitionTarget) => void },
): HTMLDivElement {
  const dom = createHoverCard("citation-hover-card", view, 160);
  const reasons = view.state.facet(citationReasonsContext);
  const several = keys.length > 1;
  if (several) dom.classList.add("hover-card-sections");
  dom.setAttribute("role", "group");
  for (const target of keys) {
    const section = several ? element("div", "hover-card-section") : dom;
    const citation = citationFor(data, target.key);
    if (citation) fillCitationEntry(section, view, citation, data, { ...host, reasons, keyboard: false, target, compact: several });
    else unresolvedEntry(section, target.key, i18n._(msg`No entry with this key in the project's bibliography.`));
    if (several) dom.append(section);
  }
  if (!several) {
    const only = keys[0];
    dom.setAttribute("aria-label", only ? (citationFor(data, only.key)?.title || only.key) : "");
  }
  return dom;
}

/** A key or label nothing in the project defines: the key as written and why there is nothing to show. */
function unresolvedEntry(dom: HTMLElement, key: string, reason: string): void {
  dom.append(element("span", "citation-card-key", key));
  const note = element("span", "hover-card-unresolved", reason);
  note.prepend(factIcon(WARNING_ICON));
  dom.append(note);
}

const citationFor = (data: LatexEditorLiveData, key: string) =>
  data.citations.find((item) => item.key.toLocaleLowerCase() === key.toLocaleLowerCase());

const setKeyboardCard = StateEffect.define<Tooltip | null>();

/** The citation card ⌥⌘K opened; any edit or caret move closes it. */
const keyboardCard = StateField.define<Tooltip | null>({
  create: () => null,
  update(card, transaction) {
    for (const effect of transaction.effects) if (effect.is(setKeyboardCard)) return effect.value;
    return card && (transaction.docChanged || transaction.selection) ? null : card;
  },
  provide: (field) => showTooltip.from(field),
});

/** The open file and its citation reasons, which the card lists and edits. */
export type CitationReasonsContext = { currentPath: string; api: CitationReasonsApi };

/** The editor's reasons context, for the cards Visual mode draws on its chips. */
export const citationReasonsContext = Facet.define<CitationReasonsContext, CitationReasonsContext | undefined>({
  combine: (values) => values[0],
});

/** The card on hover, and the field that holds the one ⌥⌘K opens (see `citationCardAtCursor`). */
export function citationTooltips(
  live: () => LatexEditorLiveData,
  onGotoDefinition?: (target: DefinitionTarget) => void,
  reasons?: CitationReasonsContext,
): Extension {
  return [keyboardCard, reasons ? citationReasonsContext.of(reasons) : [], hoverTooltip((view, position, side) => {
    if (coveredByVisual(view.state, position, side)) return null;
    // The suggestion menu and the card would stack over the same key, and
    // the card would vanish as the pointer crossed into the menu.
    if (reasons?.api.editing(view.state) || completionStatus(view.state) !== null) return null;
    const target = citationHoverTarget(view.state.doc.toString(), position);
    const data = live();
    const citation = target && citationFor(data, target.key);
    if (!target || !citation) return null;
    return {
      pos: target.from,
      end: target.to,
      above: true,
      create() {
        const close = () => view.dispatch({ effects: closeHoverTooltips });
        return {
          dom: citationCard(view, citation, data, { keyboard: false, close, onGotoDefinition, target, reasons }),
          // Rises straight from the key, even under a comment (hover-anchor.ts).
          getCoords: hoverAnchor(view, target.from),
        };
      },
    };
  }, { hoverTime: CITATION_HOVER_MS }), EditorView.updateListener.of((update) => {
    // Typing into the key under a card opens the menu; the menu takes its place.
    if (completionStatus(update.state) !== null && completionStatus(update.startState) === null) {
      update.view.dispatch({ effects: closeHoverTooltips });
    }
  })];
}

/**
 * Opens the card for the citation key at the caret with its first action
 * focused, so the keyboard reaches what a pointer reaches on hover. Tab walks
 * the actions; Escape, or focus leaving the card, closes it and Escape gives
 * the caret back.
 */
export function citationCardAtCursor(
  live: () => LatexEditorLiveData,
  onGotoDefinition?: (target: DefinitionTarget) => void,
  reasons?: CitationReasonsContext,
): Command {
  return (view) => {
    const target = citationHoverTarget(view.state.doc.toString(), view.state.selection.main.head);
    const data = live();
    const citation = target && citationFor(data, target.key);
    if (!target || !citation) return false;
    // A menu open from typing in the key gives way to the card.
    closeCompletion(view);
    const close = () => {
      if (view.state.field(keyboardCard, false)) view.dispatch({ effects: setKeyboardCard.of(null) });
    };
    view.dispatch({
      effects: setKeyboardCard.of({
        pos: target.from,
        end: target.to,
        above: true,
        create() {
          const dom = citationCard(view, citation, data, { keyboard: true, close, onGotoDefinition, target, reasons });
          dom.addEventListener("keydown", (event) => {
            if (event.key !== "Escape") return;
            event.preventDefault();
            event.stopPropagation();
            close();
            view.focus();
          });
          // A click keeps focus where it is (WebKit would otherwise blur
          // the focused action on mousedown and close the card under it).
          dom.addEventListener("mousedown", (event) => event.preventDefault());
          dom.addEventListener("focusout", (event) => {
            if (!(event.relatedTarget instanceof Node && dom.contains(event.relatedTarget))) close();
          });
          // The first action takes focus, not the title, so Return runs the lead action its hint names.
          return { dom, mount: () => dom.querySelector<HTMLButtonElement>(".citation-card-actions button")?.focus() };
        },
      }),
    });
    return true;
  };
}

function figurePreview(
  imagePath: string,
  alt: string,
  loadImage: (path: string) => Promise<string | LoadedImage | null>,
  destroyed: () => boolean,
): HTMLElement {
  const mediaClassName = "reference-hover-media loading";
  const media = element("div", mediaClassName);
  media.setAttribute("role", "status");
  // The loader stands alone; its words are the status's name, not a caption.
  media.setAttribute("aria-label", i18n._(msg`Loading figure preview…`));
  const loader = element("img", "reference-hover-loader");
  loader.src = infinityLoaderUrl;
  loader.alt = "";
  media.append(loader);
  const settle = (content: string | Node) => {
    if (destroyed()) return;
    media.classList.remove("loading");
    media.removeAttribute("aria-label");
    media.replaceChildren(content);
  };
  void loadImage(imagePath).then((loaded) => {
    const source = imageSource(loaded);
    if (!source) return settle(i18n._(msg`Preview unavailable for this figure format.`));
    const image = element("img");
    image.src = source;
    image.alt = alt;
    image.addEventListener("load", () => markPaper(image), { once: true });
    settle(image);
  }).catch(() => settle(i18n._(msg`Figure preview could not be loaded.`)));
  return media;
}

let equationModule: typeof import("./equation-card") | null = null;

/**
 * The equation a label names, set by KaTeX once it has loaded; until then,
 * and when KaTeX cannot set it, its source.
 */
function equationPreview(body: string, macros: Record<string, string> | undefined, destroyed: () => boolean): HTMLElement {
  const preview = element("div", "reference-hover-equation");
  preview.append(element("pre", "", body));
  const settle = (module: typeof import("./equation-card")) => {
    equationModule = module;
    const html = module.equationHtml(body, macros);
    if (!html || destroyed()) return;
    const math = element("div", "reference-hover-math");
    math.innerHTML = html;
    preview.replaceChildren(math);
  };
  if (equationModule) settle(equationModule);
  else void import("./equation-card").then(settle);
  return preview;
}

/**
 * The math around the label's own `\label` in the edited file, which may not
 * be saved yet; else the project index's snippet of a saved equation.
 */
function equationBody(text: string, reference: ReferenceInfo): string | null {
  const at = text.indexOf(`\\label{${reference.label}}`);
  if (at < 0) return reference.kind === "equation" ? reference.snippet : null;
  const region = mathRegionAt(text, at);
  return region?.display ? region.source : null;
}

/** "(3), page 4 in the last build": what the last build numbered the label, once its `.aux` is read. */
function compiledFact(data: LatexEditorLiveData, reference: ReferenceInfo, destroyed: () => boolean): HTMLElement | null {
  if (!data.compiledBuild) return null;
  const line = element("span", "reference-hover-number");
  line.hidden = true;
  void compiledLabels(data.projectRoot, data.compiledBuild).then((labels) => {
    const compiled = labels.get(reference.label);
    if (!compiled?.number || destroyed()) return;
    const number = reference.kind === "equation" ? `(${compiled.number})` : compiled.number;
    const { page } = compiled;
    line.textContent = page ? i18n._(msg`${number}, page ${page} in the last build`) : number;
    line.hidden = false;
  });
  return line;
}

/** What a reference card needs beyond the label: the edited text, the figure loader and the jump. */
type ReferenceCardHost = {
  data: LatexEditorLiveData;
  /** The edited file's text, which may hold the label's equation unsaved. */
  text: string;
  loadImage?: (path: string) => Promise<string | LoadedImage | null>;
  destroyed: () => boolean;
  close: () => void;
  onGotoDefinition?: (target: DefinitionTarget) => void;
};

/** A label's target, as a reference card shows it: its kind, title or caption, number, preview, file and Go to. */
function fillReferenceEntry(dom: HTMLElement, reference: ReferenceInfo, host: ReferenceCardHost): void {
  const { data, text, loadImage, destroyed } = host;
  const { imagePath } = reference;
  if (imagePath && loadImage) dom.append(figurePreview(imagePath, reference.title || reference.label, loadImage, destroyed));
  const heading = reference.title || reference.label;
  const title = element("strong", "", heading);
  title.title = heading;
  const kind = element("small");
  kind.append(element("span", "reference-hover-kind", referenceKindLabel(reference.kind)), ` ${reference.label}`);
  kind.title = reference.label;
  dom.append(kind, title);
  const fact = compiledFact(data, reference, destroyed);
  if (fact) dom.append(fact);
  const equation = equationBody(text, reference);
  if (equation) dom.append(equationPreview(equation, data.katexMacros, destroyed));
  else if (reference.snippet) dom.append(element("pre", "", reference.snippet));
  const where = element("em", "", reference.path);
  where.title = reference.path;
  dom.append(where);
  const { onGotoDefinition } = host;
  if (!onGotoDefinition) return;
  const bar = citationActionBar([{
    label: i18n._(msg`Go to`),
    lead: true,
    run: () => {
      host.close();
      onGotoDefinition({ kind: "reference", path: reference.path, line: reference.line, label: reference.label });
    },
  }]);
  const modifier = comboKeys({ key: "", mod: true })[0];
  bar.querySelector("button")!.title = i18n._(msg`${modifier}-click the reference to go there directly`);
  dom.append(bar);
}

/** The labels the project defines, the last definition of each winning, as in the project index. */
const referencesByLabel = (data: LatexEditorLiveData) => new Map(data.references.map((item) => [item.label, item]));

/**
 * The card for the labels of one reference command (`\cref{a,b}` names two),
 * one section per label; a label nothing defines says so.
 */
export function referenceKeysCard(view: EditorView, keys: readonly string[], host: ReferenceCardHost): HTMLDivElement {
  const dom = createHoverCard("reference-hover-card", view, 180);
  const several = keys.length > 1;
  if (several) dom.classList.add("hover-card-sections");
  const references = referencesByLabel(host.data);
  for (const key of keys) {
    const section = several ? element("div", "hover-card-section") : dom;
    const reference = references.get(key);
    if (reference) fillReferenceEntry(section, reference, host);
    else unresolvedEntry(section, key, i18n._(msg`No \\label with this name in the project.`));
    if (several) dom.append(section);
  }
  return dom;
}

export function referenceTooltips(
  live: () => LatexEditorLiveData,
  loadImage?: (path: string) => Promise<string | LoadedImage | null>,
  onGotoDefinition?: (target: DefinitionTarget) => void,
) {
  return hoverTooltip((view, position, side) => {
    if (coveredByVisual(view.state, position, side)) return null;
    const text = view.state.doc.toString();
    const target = referenceHoverTarget(text, position);
    const data = live();
    const reference = target && referencesByLabel(data).get(target.key);
    if (!target || !reference) return null;
    return {
      pos: target.from,
      end: target.to,
      above: true,
      create() {
        let destroyed = false;
        const dom = createHoverCard("reference-hover-card", view, 180);
        fillReferenceEntry(dom, reference, {
          data, text, loadImage, destroyed: () => destroyed, onGotoDefinition,
          close: () => view.dispatch({ effects: closeHoverTooltips }),
        });
        return { dom, getCoords: hoverAnchor(view, target.from), destroy: () => { destroyed = true; } };
      },
    };
  });
}

/**
 * The figure an `\includegraphics` path names, resolved the way the build
 * resolves it (extensions, \graphicspath). A path that names no project file
 * gets no card: the missing-figure diagnostic already says so.
 */
export function graphicsTooltips(live: () => LatexEditorLiveData, loadImage: (path: string) => Promise<string | LoadedImage | null>) {
  return hoverTooltip((view, position, side) => {
    if (coveredByVisual(view.state, position, side)) return null;
    const target = graphicsHoverTarget(view.state.doc.toString(), position);
    if (!target || /^https?:/.test(target.path)) return null;
    const data = live();
    const resolved = resolveProjectPath(target.path, data.projectPaths, "graphics", data.graphicsRoots, data.rootDocumentPath);
    if (!resolved) return null;
    return {
      pos: target.from,
      end: target.to,
      above: true,
      create() {
        let destroyed = false;
        const dom = createHoverCard("reference-hover-card", view, 180);
        dom.append(figurePreview(resolved, resolved, loadImage, () => destroyed), element("em", "", resolved));
        return { dom, getCoords: hoverAnchor(view, target.from), destroy: () => { destroyed = true; } };
      },
    };
  });
}
