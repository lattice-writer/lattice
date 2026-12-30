/**
 * A jump to a line or a comment's passage: find it in the document shown,
 * select it, centre it and mark its block for a moment.
 */
import type { Editor } from "@tiptap/core";
import { Selection, TextSelection } from "@tiptap/pm/state";
import { resolveBodyAnchor } from "../../comments/editor-comment-data";
import { focusWhenShown } from "../../focus-when-shown";
import type { VisualMarkdownEditorProps, VisualRevealTarget } from "../visual-editor-props";
import { revealPosition } from "./block-window";
import { REVEAL_FLASH_MS, setRevealFlash } from "./reveal-flash";
import type { SourceMap } from "./source-map";

/** What a jump reads of the editor's host. */
export type RevealHost = {
  editor: Editor | null;
  props: Pick<VisualMarkdownEditorProps, "editorComments" | "frontMatter">;
  /** Clears the mark the last jump left. */
  revealTimer: ReturnType<typeof setTimeout> | null;
};

/** The text offset where 1-based `line` of `text` starts, clamped to the text. */
function lineOffset(text: string, line: number): number {
  let offset = 0;
  for (let row = 1; row < line; row += 1) {
    const next = text.indexOf("\n", offset);
    if (next < 0) return offset;
    offset = next + 1;
  }
  return offset;
}

/**
 * The document range a jump lands on: the comment's anchor, or the start of
 * the line — or, for a line nothing shown sits on (a blank line, hidden
 * markup), the start of the next block that is shown.
 */
function targetRange(host: RevealHost, map: SourceMap, target: VisualRevealTarget): { from: number; to: number } | null {
  if ("commentId" in target) {
    const comment = host.props.editorComments?.find((item) => item.id === target.commentId);
    const anchor = comment && resolveBodyAnchor(host.props.frontMatter ?? "", map.text, comment);
    if (!anchor) return null;
    const from = map.offsetToPosition(anchor.from, "forward");
    const to = map.offsetToPosition(anchor.to, "backward");
    return from == null ? null : { from, to: to != null && to > from ? to : from };
  }
  const offset = lineOffset(map.text, target.line);
  const exact = map.offsetToPosition(offset, "forward");
  if (exact != null) return { from: exact, to: exact };
  const labels = map.labels();
  const label = labels.find((entry) => entry.to >= offset) ?? labels.at(-1);
  if (!label) return null;
  const from = map.offsetToPosition(label.from, "forward") ?? label.pos + 1;
  return { from, to: from };
}

/** Land on `target`: select it, center it, mark its block for a moment. False when it is not in the shown document. */
export function revealTarget(host: RevealHost, map: SourceMap | null, target: VisualRevealTarget): boolean {
  const range = map && targetRange(host, map, target);
  return Boolean(range) && landOn(host, range!);
}

/** Select `range`, center its start and mark its top-level block for a moment. */
export function landOn(host: RevealHost, range: { from: number; to: number }): boolean {
  const { editor } = host;
  if (!editor || editor.isDestroyed) return false;
  const { view } = editor;
  const { doc } = view.state;
  const from = Math.min(range.from, doc.content.size);
  const $from = doc.resolve(from);
  const blockFrom = $from.depth ? $from.before(1) : from;
  const blockNode = doc.nodeAt(blockFrom);
  const selection = range.to > from ? TextSelection.create(doc, from, Math.min(range.to, doc.content.size)) : Selection.near($from);
  // Selecting first pins (and so draws) the target's block in a windowed document.
  const transaction = view.state.tr.setSelection(selection);
  view.dispatch(blockNode ? setRevealFlash(transaction, { from: blockFrom, to: blockFrom + blockNode.nodeSize }) : transaction);
  focusWhenShown({ dom: view.dom, focus: () => view.focus(), hasFocus: () => view.hasFocus(), alive: () => !editor.isDestroyed });
  revealPosition(view, selection.from);
  if (host.revealTimer) clearTimeout(host.revealTimer);
  host.revealTimer = setTimeout(() => {
    host.revealTimer = null;
    if (!editor.isDestroyed) editor.view.dispatch(setRevealFlash(editor.view.state.tr, null));
  }, REVEAL_FLASH_MS);
  return true;
}
