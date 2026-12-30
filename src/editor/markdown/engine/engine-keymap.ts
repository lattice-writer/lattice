/**
 * Keyboard behavior of the visual engine's rich blocks (spec R-BLK-1,
 * R-BLK-7, R-BLK-11, R-PUB-18):
 *
 * - Enter never acts on the Enter that commits an IME candidate.
 * - In a table, Enter moves down the column and appends a row at the bottom.
 * - In a callout, accordion or footnote, Enter in an empty last paragraph adds
 *   a paragraph instead of leaving the block.
 * - Mod-Enter leaves a code block, where Enter only adds lines.
 * - A callout or accordion an edit empties gets an empty paragraph back.
 * - Backspace or Delete on an empty line that opens the document removes it.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { Extension, type Editor } from "@tiptap/core";
import { GapCursor } from "@tiptap/pm/gapcursor";
import { NodeSelection, Plugin, PluginKey, Selection, TextSelection, type Transaction } from "@tiptap/pm/state";
import { changedBlockRanges } from "./changed-ranges";
import { ENGINE_SHORTCUTS } from "./engine-shortcuts";
import { isItem, isList } from "./list-fold-model";
import { zoomedPos } from "./list-zoom";
import { COMPONENTS_WITH_BODY } from "./mdx-components";
import { moveDownOrAppendRow } from "./table-commands";

/** Containers whose empty last paragraph stays inside on Enter. */
const KEEPS_ENTER = new Set(["latticeComponent", "latticeFootnote"]);

export type ImeGuard = { composingUntil: number };

/**
 * Take out an empty line that opens the document (frontmatter aside, which is not a line of the text). Nothing is
 * above it to join, so the default Backspace does nothing there, lifts it out of a quote first, or, under
 * frontmatter, goes up into the YAML. The caret goes to the start of what follows. An empty paragraph has no
 * Markdown, so the file keeps its bytes.
 */
function removeOpeningLine(editor: Editor, backward: boolean): boolean {
  const { state } = editor;
  const { $from, empty } = state.selection;
  // A zoomed item's title keeps its own keys (list-zoom.ts).
  if (!editor.isEditable || editor.view.composing || !empty || zoomedPos(state) !== null) return false;
  if ($from.parent.type.name !== "paragraph" || $from.parent.content.size) return false;
  const first = state.doc.firstChild?.attrs.kind === "frontmatter" ? 1 : 0;
  for (let depth = 0; depth < $from.depth; depth += 1) if ($from.index(depth) !== (depth ? 0 : first)) return false;
  // Right after an input rule, Backspace gives the typed text back, as everywhere else.
  if (backward && editor.commands.undoInputRule()) return true;
  const container = $from.node(-1);
  const index = $from.index(-1);
  let transaction: Transaction;
  let at = $from.before();
  if (index + 1 < container.childCount && container.canReplace(index, index + 1)) {
    transaction = state.tr.delete(at, $from.after());
  } else if (isItem(container) && container.childCount === 2 && isList(container.child(1))) {
    // The line is an empty item's own, so the items under it take the item's place.
    const list = $from.node(-2);
    const nested = container.child(1);
    at = $from.before(-1);
    if (nested.type === list.type) transaction = state.tr.replaceWith(at, $from.after(-1), nested.content);
    else {
      at = $from.before(-2);
      const rest = list.content.cut(container.nodeSize);
      transaction = state.tr.replaceWith(at, $from.after(-2), rest.size ? [nested, list.copy(rest)] : nested);
    }
  } else return false;
  const $at = transaction.doc.resolve(at);
  const next = Selection.findFrom($at, 1) ?? Selection.near($at);
  // A selected formula or rule would go with the next Backspace of a held key; the caret before it takes nothing.
  transaction.setSelection(next instanceof NodeSelection && next.from === at ? new GapCursor($at) : next);
  editor.view.dispatch(transaction.scrollIntoView());
  return true;
}

export const EngineKeymap = Extension.create<{ ime: ImeGuard }>({
  name: "latticeEngineKeymap",
  priority: 1000,
  addOptions: () => ({ ime: { composingUntil: 0 } }),
  addKeyboardShortcuts() {
    const backspace = ({ editor }: { editor: Editor }) => removeOpeningLine(editor, true);
    const forwardDelete = ({ editor }: { editor: Editor }) => removeOpeningLine(editor, false);
    return {
      Backspace: backspace,
      "Shift-Backspace": backspace,
      "Mod-Backspace": backspace,
      "Alt-Backspace": backspace,
      Delete: forwardDelete,
      "Mod-Delete": forwardDelete,
      Enter: ({ editor }) => {
        // WebKit can deliver the Enter that commits a candidate right after compositionend.
        if (editor.view.composing || performance.now() < this.options.ime.composingUntil) return true;
        const { state } = editor;
        if (moveDownOrAppendRow(state, undefined)) return moveDownOrAppendRow(state, editor.view.dispatch);
        const { $from, empty } = state.selection;
        const parent = $from.parent;
        if (!empty || parent.type.name !== "paragraph" || parent.content.size) return false;
        const container = $from.node(-1);
        if (!container || !KEEPS_ENTER.has(container.type.name) || $from.index(-1) !== container.childCount - 1) return false;
        const after = $from.after();
        const transaction = state.tr.insert(after, state.schema.nodes.paragraph!.create());
        editor.view.dispatch(transaction.setSelection(TextSelection.create(transaction.doc, after + 1)).scrollIntoView());
        return true;
      },
      [ENGINE_SHORTCUTS.leaveCodeBlock.keys[0]]: ({ editor }) => (editor.state.selection.$from.parent.type.name === "codeBlock" ? editor.commands.exitCode() : false),
    };
  },
  addProseMirrorPlugins: () => [new Plugin({
    key: new PluginKey("latticeComponentRepair"),
    appendTransaction(transactions, _old, state) {
      const changed = transactions.filter((transaction) => transaction.docChanged);
      if (!changed.length) return null;
      // Only the blocks the edit touched can have been emptied; map their ranges to the final state.
      const empty = new Set<number>();
      for (const transaction of changed) {
        const rest = transactions.slice(transactions.indexOf(transaction) + 1);
        for (const range of changedBlockRanges(transaction)) {
          let { from, to } = range;
          for (const later of rest) {
            from = later.mapping.map(from, -1);
            to = later.mapping.map(to, 1);
          }
          state.doc.nodesBetween(from, Math.min(to, state.doc.content.size), (node, position) => {
            if (node.type.name === "latticeComponent" && COMPONENTS_WITH_BODY.has(String(node.attrs.name)) && node.childCount === 0) empty.add(position);
            return !node.isTextblock;
          });
        }
      }
      if (!empty.size) return null;
      const transaction = state.tr;
      for (const position of [...empty].sort((left, right) => right - left)) transaction.insert(position + 1, state.schema.nodes.paragraph!.create());
      return transaction;
    },
  })],
});
