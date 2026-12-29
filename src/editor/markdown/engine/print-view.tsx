/**
 * The print of a Markdown document: the document as the visual editor reads
 * it, whole, for WebKit to lay onto paper (the native app's Export PDF,
 * `gpui/docs/markdown.md`). It is drawn by one read-only engine with the
 * editor's own block views and stylesheets, so the paper looks as the page
 * does, without what belongs to the screen: no caret, selection, block
 * controls, comment pins, co-authors' carets or heading rail, no window over
 * a long document, and every image read at once instead of as it nears the
 * viewport.
 *
 * On screen it is laid out out of sight, a page wide, so its images decode
 * and its diagrams render; in print it is all the page shows
 * (print-view.css). `onDone` says when it has drawn everything, for the host
 * to print then; by then its pictures fit a page, its formulas their column or
 * table, and it wears the room each
 * heading keeps for what follows it (print-keep.ts), measured as drawn.
 */
import { useEffect, useLayoutEffect, useMemo, useReducer, useRef, type CSSProperties, type JSX } from "react";
import { createPortal } from "react-dom";
import type { AnyExtension, JSONContent } from "@tiptap/core";
import { EditorContent, useEditor } from "@tiptap/react";
import { Printing } from "../printing";
import { ProjectImageHostProvider } from "../project-image-host";
import type { VisualMarkdownEditorProps } from "../visual-editor-props";
import { CjkSpacing } from "./cjk-spacing";
import { MathMacrosContext } from "./engine-node-views";
import { engineSchema } from "./engine-schema";
import { readingExtensions } from "./editor-extensions";
import { HeadingAnchors } from "./heading-anchors";
import { openMarkdown } from "./markdown-document";
import { openOptions } from "./open-options";
import { watchDrawn } from "./print-drawn";
import { NumericColumns } from "./numeric-columns";
import { fitCells, fitFormulas, fitPages, keepWithNext } from "./print-keep";
import { useRawBlockLabels } from "./raw-block-labels";
import { TableColumnWidthsExtension } from "./table-column-widths";
import "./lattice-visual-editor.css";
import "./lattice-visual-blocks.css";
import "./fitted-page.css";
import "./print-view.css";

const EMPTY_MACROS: Record<string, string> = {};

/** Everything is drawn; the wait ran out first (what has drawn prints); or the engine cannot read the text. */
type PrintResult = "drawn" | "timed-out" | "unavailable";

/** How the print came out, and the rules it wears for that (print-keep.ts). */
type Drawn = { result: PrintResult; keep: string };

const settle = (_: Drawn | null, drawn: Drawn): Drawn | null => drawn;

export type MarkdownPrintProps = Pick<
  VisualMarkdownEditorProps,
  "text" | "activePath" | "optimizeForReading" | "textColors" | "cjkSpacing" | "numericColumns" | "macros" | "onLoadAsset" | "assetRevision" | "tableColumnWidths"
> & {
  /**
   * Draw on the light palette of this tint, whatever the window wears, with
   * these root tokens (the editor type a light palette's scope resets): a
   * dark window's page still prints on paper.
   */
  light?: { tint: string; style?: CSSProperties };
  onDone: (result: PrintResult) => void;
};

/**
 * The document the editor shows for `text`: as read, or with its line ends
 * made `\n` when only that lets the engine read it, as the editor shows it
 * (initial-document.ts); null when the engine cannot read it at all.
 */
function printedDocument(text: string, props: Pick<MarkdownPrintProps, "activePath" | "optimizeForReading" | "textColors">): JSONContent | null {
  const schema = engineSchema();
  const options = openOptions(props);
  const opened = openMarkdown(text, schema, options);
  if (!("unavailable" in opened)) return opened.doc.toJSON() as JSONContent;
  const shown = openMarkdown(text.replace(/\r\n?/g, "\n"), schema, options);
  return "unavailable" in shown ? null : shown.doc.toJSON() as JSONContent;
}

const keepExtensions = (extensions: AnyExtension[]) => extensions;

/** A print is made for one text: its props are read as it mounts, and a new text is a new print. */
export function MarkdownPrintView(props: MarkdownPrintProps): JSX.Element {
  const { text, activePath, optimizeForReading, textColors, cjkSpacing, numericColumns, tableColumnWidths, light } = props;
  const latest = useRef(props);
  useLayoutEffect(() => {
    latest.current = props;
  });
  const labels = useRawBlockLabels();
  const [extensions] = useReducer(keepExtensions, labels, (initial): AnyExtension[] => [
    ...readingExtensions(initial, { composingUntil: 0 }),
    HeadingAnchors.configure({ paper: () => Boolean(optimizeForReading) }),
    CjkSpacing.configure({ enabled: () => Boolean(cjkSpacing) }),
    NumericColumns.configure({ enabled: () => Boolean(numericColumns) }),
    TableColumnWidthsExtension.configure({ source: () => tableColumnWidths }),
  ]);
  const content = useMemo(
    () => printedDocument(text, { activePath, optimizeForReading, textColors }),
    [text, activePath, optimizeForReading, textColors],
  );
  const editor = useEditor({
    extensions,
    content,
    editable: false,
    immediatelyRender: true,
    shouldRerenderOnTransaction: false,
    editorProps: { attributes: { class: "lx-md-surface" } },
  }, [extensions, content]);

  const root = useRef<HTMLDivElement>(null);
  const [drawn, setDrawn] = useReducer(settle, null);
  useEffect(() => {
    const element = root.current;
    if (!content) {
      latest.current.onDone("unavailable");
      return;
    }
    if (!element) return;
    return watchDrawn(element, (all) => {
      const surface = element.querySelector<HTMLElement>(".lx-md-surface");
      if (surface) {
        fitPages(surface);
        fitFormulas(surface);
        fitCells(surface);
      }
      setDrawn({ result: all ? "drawn" : "timed-out", keep: surface ? keepWithNext(surface) : "" });
    });
  }, [content]);
  // Said once the rules measured as drawn are on the page, for the print to wear them.
  useEffect(() => {
    if (drawn) latest.current.onDone(drawn.result);
  }, [drawn]);

  return createPortal(
    <div
      className="lx-md-print-root"
      data-theme-preview={light ? "light" : undefined}
      data-tint-preview={light?.tint}
      style={light?.style}
      aria-hidden="true"
    >
      {drawn?.keep ? <style>{drawn.keep}</style> : null}
      <Printing.Provider value={true}>
        <MathMacrosContext.Provider value={props.macros ?? EMPTY_MACROS}>
          <ProjectImageHostProvider activePath={activePath} loadAsset={props.onLoadAsset} revision={props.assetRevision}>
            <div ref={root} className={`lx-md-editor lx-md-print${optimizeForReading ? " is-reading" : ""}`}>
              <EditorContent editor={editor} />
            </div>
          </ProjectImageHostProvider>
        </MathMacrosContext.Provider>
      </Printing.Provider>
    </div>,
    document.body,
  );
}
