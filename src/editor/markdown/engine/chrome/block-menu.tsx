/**
 * The menu a click on a grip opens (block-controls.tsx), for the block or item
 * the click selected: note on it, duplicate it, turn it into another type, select the list
 * around it, delete it.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { useReducer, useRef } from "react";
import { useLingui } from "@lingui/react/macro";
import { MessageSquareText } from "lucide-react";
import type { Editor } from "@tiptap/core";
import type { Node as PmNode } from "@tiptap/pm/model";
import { NodeSelection, Selection, TextSelection } from "@tiptap/pm/state";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger } from "../../../../components/ui/dropdown-menu";
import { dispatchBlocks, duplicateRun } from "../block-copy";
import { isFrontmatter, runAt } from "../block-move";
import { emptiedRange, isContainer } from "../containers";
import { isItem, isList } from "../list-fold-model";
import { TOOLBAR_BLOCK_TYPES } from "./selection-toolbar-items";
import { turnBlockInto } from "./selection-toolbar";
import { requestComment } from "./review-chrome";
import type { ChromeHost } from "./chrome-host";

/** The list of types replaces the focused item, and nothing else in a non-modal menu takes the focus. */
const focusOnMount = (element: HTMLElement | null) => element?.focus();

/** Delete the node at `position`, and with it any list or container it leaves empty. */
function deleteAt(editor: Editor, position: number): void {
  const { doc } = editor.state;
  const node = doc.nodeAt(position);
  if (!node) return;
  const { from, to } = emptiedRange(doc, position, position + node.nodeSize);
  // The page keeps a line to write on.
  const transaction = from === 0 && to === doc.content.size
    ? editor.state.tr.replaceWith(from, to, editor.schema.nodes.paragraph!.create())
    : editor.state.tr.delete(from, to);
  transaction.setSelection(Selection.near(transaction.doc.resolve(Math.min(from, transaction.doc.content.size))));
  editor.view.dispatch(transaction.scrollIntoView());
}

/** The list a row's item belongs to, or the list itself. */
function listAround(doc: PmNode, position: number): number | null {
  const node = doc.nodeAt(position);
  if (node && isList(node)) return position;
  if (!isItem(node)) return null;
  return doc.resolve(position).before();
}

/** The nearest quote, callout or fold around the block at `position`. */
function containerAround(doc: PmNode, position: number): { pos: number; node: PmNode } | null {
  const $at = doc.resolve(position);
  for (let depth = $at.depth; depth > 0; depth -= 1) {
    if (isContainer($at.node(depth))) return { pos: $at.before(depth), node: $at.node(depth) };
  }
  return null;
}

/** Text a block type can be given: a paragraph, heading, list, quote or code, not an image, table or kept source. */
function changesType(node: PmNode): boolean {
  if (node.type.name === "paragraph") return !(node.childCount === 1 && node.firstChild!.type.name === "image");
  return isItem(node) || isList(node) || ["heading", "blockquote", "codeBlock"].includes(node.type.name);
}

export function BlockMenu({ editor, position, anchor, container, host, onClose }: {
  editor: Editor;
  host: ChromeHost;
  position: number;
  /** Where in the controls' layer the menu hangs: the grip that was clicked. */
  anchor: { left: number; top: number };
  container: HTMLElement;
  onClose: () => void;
}) {
  const { t, i18n } = useLingui();
  const [types, showTypes] = useReducer(() => true, false);
  const pressedText = useRef(false);
  const annotating = useRef(false);
  const node = editor.state.doc.nodeAt(position);
  const list = listAround(editor.state.doc, position);
  if (!node) return null;
  const around = containerAround(editor.state.doc, position);
  const wholeAround = !around ? null : around.node.type.name === "blockquote" ? t`Select whole quote`
    : around.node.attrs.name === "Callout" ? t`Select whole callout` : t`Select whole fold`;
  const select = (at: number) => editor.view.dispatch(editor.state.tr.setSelection(NodeSelection.create(editor.state.doc, at)));
  return (
    <DropdownMenu open modal={false} onOpenChange={(open) => { if (!open) onClose(); }}>
      <DropdownMenuTrigger asChild>
        <span className="lx-md-block-menu-anchor" style={anchor} aria-hidden="true" />
      </DropdownMenuTrigger>
      <DropdownMenuContent
        container={container}
        align="start"
        // Left to the browser, a press in the text of a busy page was lost: the block selection was written back
        // over its caret. So the caret is put there now, and the closing menu must not focus the editor again.
        onPointerDownOutside={(event) => {
          const press = event.detail.originalEvent;
          const { view } = editor;
          if (press.button !== 0 || press.shiftKey || !view.dom.contains(press.target as Node)) return;
          // A widget in the text (a task box, a code block's header) may take no focus of its own.
          const owner = (press.target as Element).closest("[contenteditable], button, input");
          if (owner && owner.getAttribute("contenteditable") !== "true") return;
          const at = view.posAtCoords({ left: press.clientX, top: press.clientY });
          if (!at) return;
          pressedText.current = true;
          view.dispatch(view.state.tr.setSelection(TextSelection.near(view.state.doc.resolve(at.pos))));
        }}
        onCloseAutoFocus={(event) => {
          event.preventDefault();
          if (editor.isDestroyed || pressedText.current) return;
          // Asked for once the menu is gone, or its closing would take the focus from the composer's field.
          if (annotating.current) requestComment(host);
          else editor.view.focus();
        }}
      >
        {types
          ? TOOLBAR_BLOCK_TYPES.map((type, index) => (
            <DropdownMenuItem key={type.id} ref={index === 0 ? focusOnMount : undefined} onSelect={() => turnBlockInto(editor, type.id)}>{i18n._(type.label)}</DropdownMenuItem>
          ))
          : (
            <>
              {host.props().onCreateComment && (
                <>
                  <DropdownMenuItem onSelect={() => { annotating.current = true; }}>
                    <MessageSquareText size={14} aria-hidden="true" />{host.props().annotationComposer ? t`Annotate` : t`Comment`}
                  </DropdownMenuItem>
                  <DropdownMenuSeparator />
                </>
              )}
              {!isFrontmatter(node) && <DropdownMenuItem onSelect={() => dispatchBlocks(editor, (state) => duplicateRun(state, runAt(state, position)))}>{t`Duplicate`}</DropdownMenuItem>}
              {changesType(node) && (
                <DropdownMenuItem
                  onSelect={(event) => {
                    event.preventDefault();
                    showTypes();
                  }}
                >
                  {t`Turn into…`}
                </DropdownMenuItem>
              )}
              {list !== null && list !== position && <DropdownMenuItem onSelect={() => select(list)}>{t`Select whole list`}</DropdownMenuItem>}
              {around && <DropdownMenuItem onSelect={() => select(around.pos)}>{wholeAround}</DropdownMenuItem>}
              <DropdownMenuSeparator />
              <DropdownMenuItem onSelect={() => deleteAt(editor, position)}>{t`Delete`}</DropdownMenuItem>
            </>
          )}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
