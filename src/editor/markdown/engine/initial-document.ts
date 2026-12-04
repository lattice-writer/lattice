/**
 * The visual editor's first document, read before its view exists, and that
 * document's baseline moved onto the view's schema once it does.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import type { JSONContent } from "@tiptap/core";
import type { Editor } from "@tiptap/react";
import type { VisualMarkdownEditorProps } from "../visual-editor-props";
import { mayDrawInWindow } from "./block-window";
import { engineSchema } from "./engine-schema";
import { openMarkdown, type MarkdownBaseline } from "./markdown-document";
import { openOptions } from "./open-options";

/**
 * The first document, read while the editor is created: node views built
 * during editor creation mount on Tiptap's deferred path, outside React's
 * lifecycle (R-PUB-10). Later loads are scheduled the same way. A long
 * document is not read here: the editor is created before its plugins, and
 * only they draw it in a window, so it loads as a file switch does
 * (`deferred`).
 */
export function initialDocument(props: VisualMarkdownEditorProps) {
  if (mayDrawInWindow(props.text)) return { content: null, baseline: null, unavailable: false, deferred: true };
  const schema = engineSchema();
  const options = openOptions(props);
  const opened = openMarkdown(props.text, schema, options);
  if (!("unavailable" in opened)) return { content: opened.doc.toJSON() as JSONContent, baseline: opened.baseline, unavailable: false };
  const shown = openMarkdown(props.text.replace(/\r\n?/g, "\n"), schema, options);
  return { content: "unavailable" in shown ? null : shown.doc.toJSON() as JSONContent, baseline: null, unavailable: true };
}

/**
 * The first baseline was read with the view-less schema; ProseMirror compares
 * nodes by schema, so move it onto the editor's own nodes, which were built
 * from the same blocks.
 */
export function rebindBaseline(baseline: MarkdownBaseline, editor: Editor): MarkdownBaseline {
  const first = baseline.entries[0]?.node;
  if (!first || first.type.schema === editor.schema) return baseline;
  const { doc } = editor.state;
  const entries = baseline.entries.map((entry, index) => ({
    ...entry,
    node: doc.childCount === baseline.entries.length ? doc.child(index) : editor.schema.nodeFromJSON(entry.node.toJSON()),
  }));
  return { ...baseline, entries };
}
