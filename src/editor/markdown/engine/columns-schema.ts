/**
 * Blocks side by side: a row of two to four columns, each holding ordinary
 * blocks, written as a one-row HTML table (columns-source.ts).
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { Node } from "@tiptap/core";

export const COLUMNS = "latticeColumns";
export const COLUMN = "latticeColumn";

/**
 * `count` is how many columns the widths were laid out for: where it and the
 * columns differ, a column has come or gone and the widths are laid out again
 * (columns-tidy.ts). Widths the author wrote are never touched otherwise.
 */
/* eslint-disable lingui/no-unlocalized-strings -- ProseMirror content expressions */
export const Columns = Node.create({
  name: COLUMNS,
  group: "block",
  // One column is allowed so that taking the second away is a valid step; columns-tidy.ts then unwraps it.
  content: "latticeColumn+",
  defining: true,
  isolating: true,
  addAttributes: () => ({
    count: { default: 0, rendered: false, parseHTML: (element) => element.querySelectorAll(":scope > [data-lattice-column]").length },
  }),
  parseHTML: () => [{ tag: "div[data-lattice-columns]" }],
  renderHTML: () => ["div", { class: "lx-md-columns", "data-lattice-columns": "" }, 0],
});

/** One column; `width` is its share of the line in percent, `inner` and `bodyKey` keep an unchanged body's bytes. */
export const Column = Node.create({
  name: COLUMN,
  content: "block+",
  defining: true,
  isolating: true,
  selectable: false,
  addAttributes: () => ({
    width: {
      default: 49,
      parseHTML: (element) => Number(element.getAttribute("data-width")) || 49,
      renderHTML: ({ width }) => ({ "data-width": String(width), style: `flex: ${Number(width)} 1 0` }),
    },
    inner: { default: null, rendered: false },
    bodyKey: { default: null, rendered: false },
  }),
  parseHTML: () => [{ tag: "div[data-lattice-column]" }],
  renderHTML: ({ HTMLAttributes }) => ["div", { ...HTMLAttributes, class: "lx-md-column", "data-lattice-column": "" }, 0],
});
/* eslint-enable lingui/no-unlocalized-strings */
