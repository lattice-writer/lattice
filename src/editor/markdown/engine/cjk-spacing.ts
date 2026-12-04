/**
 * CJK typesetting on the writing surface, drawn only: the file's characters
 * never change, so a `.md` file synced to Overleaf or Git diffs the same.
 *
 * - Space between ideographs and Latin letters or digits (CLREQ §3.2.2,
 *   JLREQ §3.2.3): an eighth of an em, as CSS Text 4's `text-autospace`
 *   draws it. A WebKit with `text-autospace` takes the CSS (the
 *   surface's `data-cjk-spacing="css"`); an older one (macOS 14 and 15)
 *   gets the same space as a margin after the character before the boundary.
 * - Adjacent punctuation set at half width (CLREQ §3.1.6, JLREQ §3.1.4;
 *   CSS Text 4 `text-spacing-trim: trim-adjacent`): a fullwidth closing mark
 *   followed by a closing mark or a middle dot loses the blank half after its
 *   ink, and an opening mark after an opening mark, a closing mark or a middle
 *   dot loses the blank half before it. No WebKit has `text-spacing-trim`,
 *   and PingFang SC, the surface's CJK face, has no `halt` feature, so the
 *   half comes off as a negative margin. PingFang SC draws closing marks (and
 *   `：；？！`, which Simplified Chinese sets like them) in the left half of
 *   the em and opening marks in the right half; the middle dot is centred, so
 *   it is never trimmed itself.
 *
 * Code (blocks and spans) is left as written, and an inline node (math, a
 * citation, a wiki link) breaks a run. A keystroke re-reads only the
 * top-level blocks it touched (R-PERF-10).
 *
 * Clean implementation for Lattice from the W3C CLREQ and JLREQ notes.
 */
import { Extension } from "@tiptap/core";
import type { Node as PmNode } from "@tiptap/pm/model";
import { Plugin, PluginKey } from "@tiptap/pm/state";
import { Decoration, DecorationSet } from "@tiptap/pm/view";
import { changedBlockRanges } from "./changed-ranges";

const IDEOGRAPH = /[\p{sc=Han}\p{sc=Hiragana}\p{sc=Katakana}\p{sc=Bopomofo}]/u;
// Fullwidth Latin (U+FF01–FF5E) already carries its own space.
const ALPHANUMERIC = /[\p{sc=Latin}\p{sc=Greek}\p{sc=Cyrillic}\p{Nd}]/u;
const FULLWIDTH = /[\uFF00-\uFFEF]/u;
const CLOSING = new Set("、。，．：；？！）」』】》〉〕〗〙〛｝］");
const OPENING = new Set("（「『【《〈〔〖〘〚｛［");
const MIDDLE_DOT = new Set("・");

const isIdeograph = (char: string) => IDEOGRAPH.test(char);
const isAlphanumeric = (char: string) => ALPHANUMERIC.test(char) && !FULLWIDTH.test(char);

/** What a run reads in place of code or an inline node: nothing spaces or trims across it. */
const BREAK = "\uFFFC";

export type CjkMark = { offset: number; kind: "space" | "trim-end" | "trim-start" };

/**
 * The marks one run of text gets, by UTF-16 offset: `space` on an ideograph
 * or alphanumeric followed directly by the other, and the punctuation trims
 * above. With `autospace` false the spaces are left to CSS.
 */
export function cjkMarks(text: string, autospace: boolean): CjkMark[] {
  const marks: CjkMark[] = [];
  for (let index = 0; index + 1 < text.length; index += 1) {
    const char = text[index]!;
    const next = text[index + 1]!;
    if (char === BREAK || next === BREAK) continue;
    if (autospace && ((isIdeograph(char) && isAlphanumeric(next)) || (isAlphanumeric(char) && isIdeograph(next)))) {
      marks.push({ offset: index, kind: "space" });
    }
    if (CLOSING.has(char) && (CLOSING.has(next) || MIDDLE_DOT.has(next))) marks.push({ offset: index, kind: "trim-end" });
    if (OPENING.has(next) && (OPENING.has(char) || CLOSING.has(char) || MIDDLE_DOT.has(char))) marks.push({ offset: index + 1, kind: "trim-start" });
  }
  return marks;
}

const CLASSES: Record<CjkMark["kind"], string> = {
  space: "lx-cjk-space",
  "trim-end": "lx-cjk-trim-end",
  "trim-start": "lx-cjk-trim-start",
};

/** A textblock's text and the document position of each UTF-16 unit; code and inline nodes read as breaks. */
function blockRun(block: PmNode, start: number): { text: string; positions: number[] } {
  let text = "";
  const positions: number[] = [];
  block.forEach((child, offset) => {
    const at = start + offset;
    if (!child.isText || child.marks.some((mark) => mark.type.spec.code)) {
      text += BREAK;
      positions.push(at);
      return;
    }
    const value = child.text!;
    for (let index = 0; index < value.length; index += 1) positions.push(at + index);
    text += value;
  });
  return { text, positions };
}

function decorationsBetween(doc: PmNode, from: number, to: number, autospace: boolean): Decoration[] {
  const decorations: Decoration[] = [];
  doc.nodesBetween(from, to, (node, pos) => {
    if (!node.isTextblock) return true;
    if (node.type.spec.code) return false;
    const { text, positions } = blockRun(node, pos + 1);
    for (const mark of cjkMarks(text, autospace)) {
      const at = positions[mark.offset]!;
      decorations.push(Decoration.inline(at, at + 1, { class: CLASSES[mark.kind] }));
    }
    return false;
  });
  return decorations;
}

/** Whether this WebKit spaces CJK and Latin itself. */
const cssAutospace = () => typeof CSS !== "undefined" && typeof CSS.supports === "function" && CSS.supports("text-autospace", "normal");

const cjkKey = new PluginKey<DecorationSet>("latticeCjkSpacing");

type CjkSpacingOptions = { enabled: () => boolean; cssAutospace: () => boolean };

/** Off unless the host turns it on: the native app's editor does, the classic app does not. */
export const CjkSpacing = Extension.create<CjkSpacingOptions>({
  name: "latticeCjkSpacing",
  addOptions: () => ({ enabled: () => false, cssAutospace }),
  addProseMirrorPlugins() {
    if (!this.options.enabled()) return [];
    const autospace = !this.options.cssAutospace();
    const between = (doc: PmNode, from: number, to: number) => decorationsBetween(doc, from, to, autospace);
    return [new Plugin<DecorationSet>({
      key: cjkKey,
      state: {
        init: (_config, state) => DecorationSet.create(state.doc, between(state.doc, 0, state.doc.content.size)),
        apply: (transaction, current) => {
          if (!transaction.docChanged) return current;
          let next = current.map(transaction.mapping, transaction.doc);
          for (const range of changedBlockRanges(transaction)) {
            next = next.remove(next.find(range.from, range.to)).add(transaction.doc, between(transaction.doc, range.from, range.to));
          }
          return next;
        },
      },
      props: {
        decorations: (state) => cjkKey.getState(state),
        attributes: { "data-cjk-spacing": autospace ? "drawn" : "css" },
      },
    })];
  },
});
