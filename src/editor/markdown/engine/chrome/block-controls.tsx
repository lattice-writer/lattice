/**
 * Block controls (spec R-CHR-5, R-FMT-15, R-FMT-16): hovering a list row, or
 * any block (also one inside an item, quote or callout), shows "Add block
 * below" and a grip for it, one set at a time, in the gutter left of the
 * outermost block, or of the block itself in a row of columns, where only the
 * first column has room for both (block-targets.ts). The grip moves its block by pointer drag
 * (item-drag.ts), and a click selects it and opens its menu (block-menu.tsx).
 * Add below inserts a line holding `/`, so the slash menu opens there; with ⌥
 * held it goes above.
 * Mod-Shift-↑/↓ move the block around the caret.
 *
 * The pointer drag is ProseMirror transactions, not native drag and drop, so
 * it behaves the same in WebKit.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
/* eslint-disable react-refresh/only-export-components -- the keymap belongs with the controls */
import { useEffect, useRef, useState, type PointerEvent as ReactPointerEvent } from "react";
import { useLingui } from "@lingui/react/macro";
import { Extension, type Editor } from "@tiptap/core";
import { NodeSelection, Selection, TextSelection } from "@tiptap/pm/state";
import { Focus, GripVertical, Plus } from "lucide-react";
import { altKeyLabel } from "../../../../app/key-combos";
import { chooseBlock } from "../block-keys";
import { isFrontmatter } from "../block-move";
import { moveBlockDown, moveBlockUp } from "../block-moves";
import { ENGINE_SHORTCUTS } from "../engine-shortcuts";
import { isItem, isList } from "../list-fold-model";
import { listFoldsActive } from "../list-folds";
import { zoomTo, zoomedPos } from "../list-zoom";
import type { ChromeHost } from "./chrome-host";
import { isMarqueeSelecting } from "./block-marquee";
import { BlockMenu } from "./block-menu";
import { rowKind, targetAt, type Target } from "./block-targets";
import { beginItemDrag, isItemDragging } from "./item-drag";
import { drafting } from "../draft-lock";

/** What puts a numbered pin beside a block: a note's passage in it, or a frame that carries the number. */
const PINNED = "[data-lx-comment-pin], [data-lx-comment-block][data-annotation-number]";

export const BlockMoveKeymap = Extension.create({
  name: "latticeBlockMoves",
  addKeyboardShortcuts: () => ({
    [ENGINE_SHORTCUTS.moveBlock.keys[0]]: ({ editor }) => moveBlockUp(editor.state, editor.view.dispatch, listFoldsActive(editor.state)),
    [ENGINE_SHORTCUTS.moveBlock.keys[1]]: ({ editor }) => moveBlockDown(editor.state, editor.view.dispatch, listFoldsActive(editor.state)),
  }),
});

/** How the host keeps its view still around a change: the block to hold in place, where it was, and one to reveal. */
type ViewportLock = (anchor: HTMLElement | null, anchorTop: number | null, reveal: HTMLElement | null) => void;

/**
 * Insert a line holding `/` after the block at `position`, or before it when
 * `above`, caret after the slash: a paragraph beside a block, a sibling item
 * (unticked) beside an item and all it holds, and above a list an item at its
 * head. The block acted on stays where it is on screen and the new
 * line is brought into view: by the host when it can hold its view (`lock`),
 * else here.
 */
function addBlock(editor: Editor, position: number, above: boolean, lock?: ViewportLock) {
  let node = editor.state.doc.nodeAt(position);
  if (!node) return;
  // Nothing goes above the front matter.
  const before = above && !isFrontmatter(node);
  if (before && isList(node)) {
    position += 1;
    node = node.firstChild!;
  }
  const anchor = editor.view.nodeDOM(position) as HTMLElement | null;
  const anchorTop = anchor?.getBoundingClientRect().top ?? null;
  const at = before ? position : position + node.nodeSize;
  const paragraph = editor.schema.nodes.paragraph!.create(null, editor.schema.text("/"));
  const line = isItem(node) ? node.type.create(node.type.name === "taskItem" ? { ...node.attrs, checked: false } : null, paragraph) : paragraph;
  const caret = at + (isItem(node) ? 3 : 2);
  const transaction = editor.state.tr.insert(at, line);
  transaction.setSelection(TextSelection.create(transaction.doc, caret));
  editor.view.dispatch(transaction);
  editor.view.focus();
  if (lock) lock(anchor, anchorTop, editor.view.nodeDOM(at) as HTMLElement | null);
  else revealBelow(editor, caret);
}

/** Bring a caret below the fold into view with some room to spare, without jumping otherwise. */
function revealBelow(editor: Editor, position: number) {
  const scroller = editor.view.dom.closest(".markdown-preview-content, .editor-doc-scroll") as HTMLElement | null;
  if (!scroller) return;
  const caret = editor.view.coordsAtPos(position);
  const bounds = scroller.getBoundingClientRect();
  const room = 40;
  if (caret.bottom + room > bounds.bottom) scroller.scrollTop += caret.bottom + room - bounds.bottom;
}

const isRtl = (element: HTMLElement) => getComputedStyle(element).direction === "rtl";

/**
 * Blocks whose text starts below the top of their box: the first note of a
 * run opens under a rule (lattice-visual-blocks.css), so the controls follow
 * the note's first line instead of its border.
 */
const FIRST_LINE_BLOCKS = new Set(["latticeFootnote"]);

/** The viewport top and height of a first-line block's first line of text, else null. */
function firstLineOf(editor: Editor, target: Target): { top: number; height: number } | null {
  if (target.kind !== "block" || !FIRST_LINE_BLOCKS.has(editor.state.doc.nodeAt(target.position)?.type.name ?? "")) return null;
  const start = Selection.findFrom(editor.state.doc.resolve(target.position + 1), 1, true);
  if (!start) return null;
  const caret = editor.view.coordsAtPos(start.from);
  return caret.bottom > caret.top ? { top: caret.top, height: caret.bottom - caret.top } : null;
}

/** The controls' height (`.lx-md-block-control`, lattice-visual-chrome.css): the band they centre on. */
const CONTROLS_HEIGHT = 24;
/** A leaf block at most this tall (a rule, a line of display math) centres the controls on its box; a taller one (an image) keeps them at its top. */
const SHORT_LEAF = 64;

/**
 * The viewport band the controls centre on, else null for a text block's first
 * line: a note's first line of text, a table's first row, or a short leaf
 * block's whole box.
 */
function controlsBand(editor: Editor, target: Target): { top: number; height: number } | null {
  const line = firstLineOf(editor, target);
  if (line) return line;
  if (target.kind !== "block") return null;
  const node = editor.state.doc.nodeAt(target.position);
  if (node?.type.name === "table") {
    const row = target.element.querySelector("tr")?.getBoundingClientRect();
    if (row && row.height > 0) return { top: row.top, height: row.height };
  }
  if (!node?.isAtom) return null;
  const rect = target.element.getBoundingClientRect();
  return rect.height <= SHORT_LEAF ? { top: rect.top, height: rect.height } : null;
}

/** The controls' top in the layer: centred on their band, else on the block's first line. */
function controlsTop(editor: Editor, target: Target, origin: DOMRect): number {
  const band = controlsBand(editor, target);
  if (band) return band.top - origin.top + (band.height - CONTROLS_HEIGHT) / 2;
  const rect = target.element.getBoundingClientRect();
  const firstLine = Math.min(rect.height, parseFloat(getComputedStyle(target.element).lineHeight) || CONTROLS_HEIGHT);
  // The buttons' middle on the first line's middle, so a line shorter than they are (a body line, a heading
  // under 24px) has them hang a little above its box rather than sit low.
  return rect.top - origin.top + (firstLine - CONTROLS_HEIGHT) / 2;
}

export function BlockControls({ editor, layer, host }: { editor: Editor; layer: HTMLElement | null; host: ChromeHost }) {
  const { t } = useLingui();
  const [target, setTarget] = useState<Target | null>(null);
  const [menu, setMenu] = useState<{ position: number; anchor: { left: number; top: number } } | null>(null);
  const hideTimer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  // Read by the pointer listeners, which outlive the render that opened the menu.
  const menuOpen = useRef(false);
  useEffect(() => {
    menuOpen.current = !!menu;
  }, [menu]);

  useEffect(() => {
    if (!layer) return;
    let pointer = "";
    const onMove = (event: MouseEvent) => {
      // A browser also sends mouseover when content is redrawn under a pointer at rest, as typing does; that one
      // must not bring back the controls the edit put away. An iframe's counts even at rest (one scrolled under the
      // pointer): no later move over its page reaches here.
      const at = `${event.clientX},${event.clientY}`;
      if (event.type === "mouseover" && at === pointer && !(event.target instanceof HTMLIFrameElement)) return;
      pointer = at;
      // An open menu keeps the controls it hangs from where they are.
      if (menuOpen.current || isItemDragging(editor.view) || !editor.isEditable || drafting(editor.state)) return;
      // A box being dragged over the blocks (block-marquee.ts) would have their controls flicker past it.
      if (isMarqueeSelecting(editor.view)) {
        clearTimeout(hideTimer.current);
        setTarget(null);
        return;
      }
      const over = event.target as Element | null;
      if (over?.closest?.(".lx-md-block-controls, .lx-md-zoom-focus")) return;
      clearTimeout(hideTimer.current);
      // The section rail (document-heading-rail.tsx) has its own lane beside
      // the controls' (lattice-visual-editor.css), but a pointer on it means a
      // section: controls left up there would take a release meant for it.
      if (over?.closest?.(".visual-heading-rail")) {
        setTarget(null);
        return;
      }
      setTarget((current) => {
        const next = targetAt(editor, event.clientY, event.clientX);
        return current?.element === next?.element && current?.kind === next?.kind && current?.row?.element === next?.row?.element ? current : next;
      });
    };
    const onLeave = () => {
      if (menuOpen.current || isItemDragging(editor.view)) return;
      hideTimer.current = setTimeout(() => setTarget(null), 200);
    };
    layer.addEventListener("mousemove", onMove);
    // Moves inside an iframe's page (an HTML block) never reach here; the pointer entering it does.
    layer.addEventListener("mouseover", onMove);
    layer.addEventListener("mouseleave", onLeave);
    return () => {
      layer.removeEventListener("mousemove", onMove);
      layer.removeEventListener("mouseover", onMove);
      layer.removeEventListener("mouseleave", onLeave);
      clearTimeout(hideTimer.current);
    };
  }, [editor, layer]);

  // A document change can move or remove the hovered block; look again at the next pointer move.
  useEffect(() => {
    const reset = ({ transaction }: { transaction: { docChanged: boolean } }) => {
      if (!transaction.docChanged) return;
      setMenu(null);
      if (!isItemDragging(editor.view)) setTarget(null);
    };
    editor.on("transaction", reset);
    return () => {
      editor.off("transaction", reset);
    };
  }, [editor]);

  if (!layer) return null;
  const blockMenu = menu && <BlockMenu editor={editor} position={menu.position} anchor={menu.anchor} container={layer} host={host} onClose={() => setMenu(null)} />;
  if (!target || !target.element.isConnected || !target.column.isConnected || drafting(editor.state)) return blockMenu;
  const origin = layer.getBoundingClientRect();
  const row = target.row?.element.isConnected ? target.row : undefined;
  // Controls sit before the block: on its left, or its right in right-to-left text.
  const rtl = isRtl(target.column);
  const edge = (element: HTMLElement) => {
    const rect = element.getBoundingClientRect();
    return (rtl ? rect.right : rect.left) - origin.left;
  };
  // Every row of a block shares one column: only the height follows the pointer.
  const place = { top: controlsTop(editor, target, origin), left: edge(target.column) };
  const rowPlace = row ? { top: controlsTop(editor, { ...target, element: row.element, position: row.position, kind: "item" }, origin), left: edge(row.element) } : null;

  // The focus icon, left of the hovered row's bullet (list-zoom.ts): any item but the one the page is zoomed into.
  const zoomable = !!host.props().listFolds?.onZoom && editor.isEditable;
  const focusable = !!row && zoomable && zoomedPos(editor.state) !== row.position;
  // Where the outermost block is a list, the controls stand left of its focus icons' place on every row, shown or
  // not, so that they do not step sideways between rows.
  const first = target.column.matches("ul, ol") ? (target.column.firstElementChild as HTMLElement | null) : null;
  const clear = first && zoomable ? rowKind(first) : undefined;

  const altKey = altKeyLabel();
  const gripLabel = target.kind === "item" ? t`Select list item`
    : target.kind === "list" ? (target.listKind === "orderedList" ? t`Select numbered list` : target.listKind === "taskList" ? t`Select task list` : t`Select bulleted list`)
      : t`Select block`;

  const startDrag = (event: ReactPointerEvent) => {
    if (event.button !== 0) return;
    event.preventDefault();
    const grip = event.currentTarget.getBoundingClientRect();
    beginItemDrag(editor.view, target, event, (dragged) => {
      if (dragged || editor.isDestroyed) return;
      editor.view.dispatch(chooseBlock(editor.state.tr.setSelection(NodeSelection.create(editor.state.doc, target.position))));
      editor.view.focus();
      setMenu({ position: target.position, anchor: { left: grip.left - origin.left, top: grip.bottom - layer.getBoundingClientRect().top } });
    });
  };

  return (
    <>
    {focusable && row && rowPlace && (
      <button
        key={`focus:${row.position}`}
        type="button"
        className="lx-md-zoom-focus"
        data-list={row.kind}
        data-direction={rtl ? "rtl" : undefined}
        style={rowPlace}
        aria-label={t`Focus on this item`}
        title={t`Focus ⌘]`}
        onMouseDown={(event) => event.preventDefault()}
        onClick={() => {
          setTarget(null);
          zoomTo(editor.view, row.position, { caret: true });
          editor.view.focus();
        }}
      >
        <Focus aria-hidden="true" />
      </button>
    )}
    <div key={`${target.kind}:${target.position}`} className="lx-md-block-controls" data-kind={target.kind} data-clear={clear} data-direction={rtl ? "rtl" : undefined} data-column={target.inColumns ? "" : undefined} data-pinned={target.element.matches(PINNED) || target.element.querySelector(PINNED) ? "" : undefined} style={place} contentEditable={false}>
      <button type="button" className="lx-md-block-control" aria-label={t`Add block below`} title={t`Add block below (${altKey}-click: above)`} onMouseDown={(event) => event.preventDefault()} onClick={(event) => addBlock(editor, target.position, event.altKey, host.props().onRequestViewportLock)}>
        <Plus aria-hidden="true" />
      </button>
      <button type="button" className="lx-md-block-control is-grip" aria-label={gripLabel} title={gripLabel} onPointerDown={startDrag} onClick={(event) => event.preventDefault()}>
        <GripVertical aria-hidden="true" />
      </button>
    </div>
    {blockMenu}
    </>
  );
}
