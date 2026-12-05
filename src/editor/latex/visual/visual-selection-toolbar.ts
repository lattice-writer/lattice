/**
 * Visual mode's selection toolbar: over a selection inside the drawn page it
 * offers the formats the source editor's toolbar does -- Bold, Italic,
 * Underline, Strikethrough and Quote -- applied with the same edits
 * (`latex-format-toggle.ts`). It shows nothing where there is no plain text
 * to wrap: a selection that crosses a block or an environment, or that covers
 * a drawn widget (math, a figure, a table, a citation chip), keeps its
 * selection and gets no toolbar.
 *
 * It stands centred over the selection's first line, 8px above it and under
 * it when that line is within 52px of the editor's top, kept 8px inside the
 * editor: the source editor's own placement (`editor_panel/selection_toolbar.rs`).
 * Pressing a button never takes the editor's selection or its focus.
 */
import { EditorSelection, type EditorState, type Extension } from "@codemirror/state";
import { EditorView, ViewPlugin, type ViewUpdate } from "@codemirror/view";
import { msg } from "@lingui/core/macro";
import { i18n } from "../../../i18n";
import { element } from "../../dom-utils";
import {
  latexSelectionFormats,
  toggleLatexInline,
  toggleLatexQuote,
  type FormatEdit,
  type LatexInlineFormat,
  type LatexSelectionFormats,
} from "../latex-format-toggle";

/** The toolbar's gap above the selection, its distance from the editor's top at which it goes under, and its inset from the editor's sides. */
const GAP = 8;
const FLIP_WITHIN = 52;
const EDGE = 8;

/**
 * The source toolbar's glyphs (`tools.rs`, Lucide's bold, italic, underline
 * and strikethrough from gpui-kit-assets, and lattice-ui's `quote.svg`), as
 * stroked 24-unit paths drawn in the button's text colour.
 */
const ICONS: Record<string, readonly string[]> = {
  bold: ["M6 12h9a4 4 0 0 1 0 8H7a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1h7a4 4 0 0 1 0 8"],
  italic: ["M19 4h-9", "M14 20H5", "M15 4 9 20"],
  underline: ["M6 4v6a6 6 0 0 0 12 0V4", "M4 20h16"],
  strikethrough: ["M16 4H9a3 3 0 0 0-2.83 4", "M14 12a4 4 0 0 1 0 8H6", "M4 12h16"],
  quote: [
    "M16 3a2 2 0 0 0-2 2v6a2 2 0 0 0 2 2 1 1 0 0 1 1 1v1a2 2 0 0 1-2 2 1 1 0 0 0-1 1v2a1 1 0 0 0 1 1 6 6 0 0 0 6-6V5a2 2 0 0 0-2-2z",
    "M5 3a2 2 0 0 0-2 2v6a2 2 0 0 0 2 2 1 1 0 0 1 1 1v1a2 2 0 0 1-2 2 1 1 0 0 0-1 1v2a1 1 0 0 0 1 1 6 6 0 0 0 6-6V5a2 2 0 0 0-2-2z",
  ],
};

const SVG = "http://www.w3.org/2000/svg";

function glyph(id: string): SVGSVGElement {
  const svg = document.createElementNS(SVG, "svg");
  svg.setAttribute("class", "lx-tex-selection-toolbar-icon");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("fill", "none");
  svg.setAttribute("stroke", "currentColor");
  svg.setAttribute("stroke-width", "2");
  svg.setAttribute("stroke-linecap", "round");
  svg.setAttribute("stroke-linejoin", "round");
  svg.setAttribute("aria-hidden", "true");
  for (const d of ICONS[id] ?? []) {
    const path = document.createElementNS(SVG, "path");
    path.setAttribute("d", d);
    svg.append(path);
  }
  return svg;
}

/** One button: the format it toggles, what it is called, and the edit it writes. */
type Action = {
  id: string;
  name: () => string;
  pressed: (formats: LatexSelectionFormats) => boolean;
  edit: (state: EditorState, from: number, to: number) => FormatEdit | null;
};

const INLINE: readonly { format: LatexInlineFormat; id: string; name: () => string }[] = [
  { format: "bold", id: "bold", name: () => i18n._(msg`Bold`) },
  { format: "italic", id: "italic", name: () => i18n._(msg`Italic`) },
  { format: "underline", id: "underline", name: () => i18n._(msg`Underline`) },
  { format: "strikethrough", id: "strikethrough", name: () => i18n._(msg`Strikethrough`) },
];

const ACTIONS: readonly Action[] = [
  ...INLINE.map(({ format, id, name }) => ({
    id,
    name,
    pressed: (formats: LatexSelectionFormats) => formats.inline.has(format),
    edit: (state: EditorState, from: number, to: number) => toggleLatexInline(state.doc, from, to, format),
  })),
  {
    id: "quote",
    name: () => i18n._(msg`Quote`),
    pressed: (formats: LatexSelectionFormats) => formats.quote,
    edit: (state: EditorState, from: number, to: number) => toggleLatexQuote(state.doc, from, to),
  },
];

/**
 * Whether the selection leaves the text the formats can wrap: a blank line
 * (a new block), a command or environment inside it, or a math delimiter.
 * Inside a balanced \emph{...} or \textbf{...} the selection crosses none of
 * them, which is the balance the highlighter's own check asks of a span.
 */
function crossesStructure(state: EditorState, from: number, to: number): boolean {
  const text = state.doc.sliceString(from, to);
  if (/\n[ \t]*\n/.test(text)) return true;
  if (/\\[A-Za-z@]+/.test(text)) return true;
  return /[$]|\\\[|\\\]|\\\(|\\\)/.test(text);
}

/** Whether the drawn page shows a widget (math, a figure, a table, a chip) over the selection. */
export type WidgetCover = (state: EditorState, from: number, to: number) => boolean;

/** Visual mode's selection toolbar; `coveredByWidget` reads the drawn page's replacements. */
export function visualSelectionToolbar(coveredByWidget: WidgetCover): Extension {
  return ViewPlugin.fromClass(
    class {
      private toolbar: HTMLElement | null = null;
      private sheet: HTMLElement | null = null;

      constructor(private readonly view: EditorView) {
        this.sync();
      }

      update(update: ViewUpdate) {
        if (update.selectionSet || update.docChanged || update.viewportChanged || update.focusChanged) this.sync();
      }

      destroy() {
        this.toolbar?.remove();
        this.toolbar = null;
        this.sheet = null;
      }

      private sync() {
        const { state } = this.view;
        const range = state.selection.main;
        if (state.selection.ranges.length !== 1 || range.empty) return this.hide();
        if (crossesStructure(state, range.from, range.to)) return this.hide();
        if (coveredByWidget(state, range.from, range.to)) return this.hide();
        this.show(range.from, range.to);
      }

      private hide() {
        this.toolbar?.classList.remove("is-shown");
      }

      private show(from: number, to: number) {
        const formats = latexSelectionFormats(this.view.state.doc, from, to);
        const toolbar = this.toolbar ?? this.build();
        for (const button of toolbar.querySelectorAll<HTMLElement>("[data-action]")) {
          const action = ACTIONS.find((candidate) => candidate.id === button.dataset.action);
          button.classList.toggle("is-pressed", Boolean(action?.pressed(formats)));
        }
        toolbar.classList.add("is-shown");
        // Read the page's layout outside the update it arrived in.
        this.view.requestMeasure({
          key: this,
          read: () => ({
            box: this.sheet?.getBoundingClientRect() ?? null,
            start: this.view.coordsAtPos(from),
            end: this.view.coordsAtPos(to),
            width: toolbar.offsetWidth,
            height: toolbar.offsetHeight,
          }),
          write: (measured) => this.place(measured, toolbar),
        });
      }

      private build(): HTMLElement {
        const toolbar = element("div", "lx-tex-selection-toolbar");
        toolbar.setAttribute("role", "toolbar");
        // A press on the toolbar keeps the selection the press would otherwise drop.
        toolbar.addEventListener("mousedown", (event) => event.preventDefault());
        for (const action of ACTIONS) {
          const button = element("button", "lx-tex-selection-toolbar-button");
          button.type = "button";
          button.dataset.action = action.id;
          button.title = action.name();
          button.setAttribute("aria-label", action.name());
          button.append(glyph(action.id));
          button.addEventListener("click", (event) => {
            event.preventDefault();
            this.apply(action);
          });
          toolbar.append(button);
        }
        const sheet = this.view.scrollDOM.parentElement ?? this.view.dom;
        sheet.append(toolbar);
        this.sheet = sheet;
        this.toolbar = toolbar;
        return toolbar;
      }

      private apply(action: Action) {
        const { from, to } = this.view.state.selection.main;
        const edit = action.edit(this.view.state, from, to);
        if (!edit) return;
        this.view.dispatch({
          changes: edit.changes,
          selection: EditorSelection.single(edit.selection.anchor, edit.selection.head),
          scrollIntoView: true,
        });
        this.view.focus();
        this.sync();
      }

      private place(measured: { box: DOMRect | null; start: { left: number; right: number; top: number; bottom: number } | null; end: { left: number; right: number; top: number; bottom: number } | null; width: number; height: number }, toolbar: HTMLElement) {
        const { box, start, width, height } = measured;
        const end = measured.end ?? start;
        if (!box || !start) return;
        const left = (start.left + (end?.right ?? start.left)) / 2 - width / 2;
        // Whole page pixels, so the 1px ring lands on one row and column.
        const x = clamp(left - box.left, EDGE, Math.max(EDGE, box.width - width - EDGE));
        toolbar.style.left = `${Math.round(box.left + x) - box.left}px`;
        const above = start.top - box.top - height - GAP;
        const below = (end?.bottom ?? start.bottom) - box.top + GAP;
        const y = Math.max(0, above < FLIP_WITHIN ? below : above);
        toolbar.style.top = `${Math.round(box.top + y) - box.top}px`;
      }
    },
  );
}

function clamp(value: number, least: number, most: number): number {
  return Math.min(Math.max(value, least), most);
}
