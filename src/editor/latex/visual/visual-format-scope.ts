/**
 * Whether the toolbar's formats can wrap a Visual selection. A selection that
 * crosses a block or an environment, or covers a drawn widget (math, a figure,
 * a table, a citation chip), can only be annotated.
 */
import { Facet, type EditorState } from "@codemirror/state";

/** Whether the drawn page shows a widget over the selection; Visual mode provides it. */
export type WidgetCover = (state: EditorState, from: number, to: number) => boolean;

export const widgetCover = Facet.define<WidgetCover, WidgetCover | null>({
  combine: (values) => values[0] ?? null,
});

/**
 * A blank line (a new block), a command or environment inside the selection, or
 * a math delimiter. Inside a balanced \emph{...} or \textbf{...} the selection
 * holds none of them, which is the balance the highlighter's own check asks.
 */
function crossesStructure(text: string): boolean {
  return /\n[ \t]*\n/.test(text) || /\\[A-Za-z@]+/.test(text) || /[$]|\\\[|\\\]|\\\(|\\\)/.test(text);
}

export function formatsApply(state: EditorState, from: number, to: number): boolean {
  return !crossesStructure(state.doc.sliceString(from, to)) && !state.facet(widgetCover)?.(state, from, to);
}
