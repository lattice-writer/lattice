/**
 * Export PDF on the Markdown page. The host asks for a print and saves the
 * page as it prints, once the page says the print has drawn
 * (`gpui/crates/lattice-gpui/src/editor_panel/export_pdf.rs`):
 *
 * Host to page:
 *   md:print        { id }        lay the document's body out for paper, out of sight
 *                                 (`src/editor/markdown/engine/print-view.tsx`)
 *   md:print-done   { id }        the host has saved it, or given up: take it down
 * Page to host:
 *   md:printable    { id, result }   "drawn"; "timed-out", the wait for its images ran out and
 *                                 what has drawn prints; or "unavailable", the engine cannot read the text
 *
 * The print is the editor's reading of the text the page holds when asked,
 * on paper: a dark window's page prints on the light palette of its tint,
 * in the editor type Settings › Appearance gives it.
 */
import { useEffect, useReducer, type CSSProperties } from "react";
import { MarkdownPrintView, type MarkdownPrintProps } from "../../../src/editor/markdown/engine/print-view";
import { editorTypeTokens, useEditorType, type EditorType } from "../shared/editor-type";
import { host, useHostTheme } from "../shared/host";
import "./print.css";

type Print = { id: string; text: string };

const replace = (_: Print | null, next: Print | null) => next;

/** The print the host asked for, of the text `take` hands over then; null when none is. */
export function usePrintRequest(take: () => string): Print | null {
  const [print, setPrint] = useReducer(replace, null);
  useEffect(() => {
    const bridge = host();
    const stops = [
      bridge.on("md:print", (payload) => setPrint({ id: (payload as { id: string }).id, text: take() })),
      bridge.on("md:print-done", () => setPrint(null)),
    ];
    return () => { for (const stop of stops) stop(); };
  }, [take]);
  return print;
}

/** The editor type's root tokens, for a scope that resets them (a light palette's). */
function typeStyle(type: EditorType | null): CSSProperties | undefined {
  if (!type) return undefined;
  const style: Record<string, string> = {};
  for (const [name, value] of Object.entries(editorTypeTokens(type))) if (value !== null) style[name] = value;
  return style as CSSProperties;
}

export function PrintCopy({ print, ...props }: { print: Print } & Omit<MarkdownPrintProps, "text" | "light" | "onDone">) {
  const theme = useHostTheme();
  const editorType = useEditorType();
  const light = theme === "dark"
    ? { tint: document.documentElement.dataset.tint ?? "graphite", style: typeStyle(editorType) }
    : undefined;
  return (
    <MarkdownPrintView
      {...props}
      text={print.text}
      light={light}
      onDone={(result) => host().post("md:printable", { id: print.id, result })}
    />
  );
}
