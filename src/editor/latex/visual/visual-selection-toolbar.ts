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
          button.textContent = action.name();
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
        toolbar.style.left = `${clamp(left - box.left, EDGE, Math.max(EDGE, box.width - width - EDGE))}px`;
        const above = start.top - box.top - height - GAP;
        const below = (end?.bottom ?? start.bottom) - box.top + GAP;
        toolbar.style.top = `${Math.max(0, above < FLIP_WITHIN ? below : above)}px`;
      }
    },
  );
}

function clamp(value: number, least: number, most: number): number {
  return Math.min(Math.max(value, least), most);
}
