/**
 * The menu a click on a grip opens (block-controls.tsx), for the block or item
 * the click selected: duplicate it, turn it into another type, select the list
 * around it, delete it.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { useReducer } from "react";
import { useLingui } from "@lingui/react/macro";
import type { Editor } from "@tiptap/core";
import { Fragment, type Node as PmNode } from "@tiptap/pm/model";
import { NodeSelection, Selection } from "@tiptap/pm/state";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger } from "../../../../components/ui/dropdown-menu";
import { isItem, isList } from "../list-fold-model";
import { TOOLBAR_BLOCK_TYPES } from "./selection-toolbar-items";
import { turnBlockInto } from "./selection-toolbar";

/** A copy of the node at `position` right after it; a list takes copies of its items at its end, since two lists side by side are one. */
function duplicateAt(editor: Editor, position: number): void {
  const node = editor.state.doc.nodeAt(position);
  if (!node) return;
  const at = isList(node) ? position + node.nodeSize - 1 : position + node.nodeSize;
  const content = isList(node) ? node.content : Fragment.from(node);
  const transaction = editor.state.tr.insert(at, content);
  transaction.setSelection(NodeSelection.create(transaction.doc, at));
  editor.view.dispatch(transaction.scrollIntoView());
}

/** Delete the node at `position`, and with it any list or container it leaves empty. */
function deleteAt(editor: Editor, position: number): void {
  const { doc } = editor.state;
  let from = position;
  let node = doc.nodeAt(position);
  if (!node) return;
  let $at = doc.resolve(from);
  while ($at.depth > 0 && $at.parent.childCount === 1 && !$at.parent.canReplace(0, 1, Fragment.empty)) {
    node = $at.parent;
    from = $at.before();
    $at = doc.resolve(from);
  }
  // The page keeps a line to write on.
  const transaction = $at.depth === 0 && doc.childCount === 1
    ? editor.state.tr.replaceWith(from, from + node.nodeSize, editor.schema.nodes.paragraph!.create())
    : editor.state.tr.delete(from, from + node.nodeSize);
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

/** Text a block type can be given: a paragraph, heading, list, quote or code, not an image, table or kept source. */
function changesType(node: PmNode): boolean {
  if (node.type.name === "paragraph") return !(node.childCount === 1 && node.firstChild!.type.name === "image");
  return isItem(node) || isList(node) || ["heading", "blockquote", "codeBlock"].includes(node.type.name);
}

export function BlockMenu({ editor, position, anchor, container, onClose }: {
  editor: Editor;
  position: number;
  /** Where in the controls' layer the menu hangs: the grip that was clicked. */
  anchor: { left: number; top: number };
  container: HTMLElement;
  onClose: () => void;
}) {
  const { t, i18n } = useLingui();
  const [types, showTypes] = useReducer(() => true, false);
  const node = editor.state.doc.nodeAt(position);
  const list = listAround(editor.state.doc, position);
  if (!node) return null;
  const select = (at: number) => editor.view.dispatch(editor.state.tr.setSelection(NodeSelection.create(editor.state.doc, at)));
  return (
    <DropdownMenu open modal={false} onOpenChange={(open) => { if (!open) onClose(); }}>
      <DropdownMenuTrigger asChild>
        <span className="lx-md-block-menu-anchor" style={anchor} aria-hidden="true" />
      </DropdownMenuTrigger>
      <DropdownMenuContent
        container={container}
        align="start"
        onCloseAutoFocus={(event) => {
          event.preventDefault();
          if (!editor.isDestroyed) editor.view.focus();
        }}
      >
        {types
          ? TOOLBAR_BLOCK_TYPES.map((type) => (
            <DropdownMenuItem key={type.id} onSelect={() => turnBlockInto(editor, type.id)}>{i18n._(type.label)}</DropdownMenuItem>
          ))
          : (
            <>
              <DropdownMenuItem onSelect={() => duplicateAt(editor, position)}>{t`Duplicate`}</DropdownMenuItem>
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
              <DropdownMenuSeparator />
              <DropdownMenuItem onSelect={() => deleteAt(editor, position)}>{t`Delete`}</DropdownMenuItem>
            </>
          )}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
