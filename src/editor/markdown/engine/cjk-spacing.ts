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
 *   it is never trimmed itself. A face that centres `：；？！` (Japanese, Traditional
 *   Chinese) would need them out of the closing class. Curly quotes come from
 *   the Latin face at their own proportional width, so `。”` is left as drawn.
 *
 * Code (blocks and spans) is left as written, and an inline node (math, a
 * citation, a wiki link) breaks a run. A keystroke re-reads only the
 * top-level blocks it touched (R-PERF-10).
 *
 * Clean implementation for Lattice from the W3C CLREQ and JLREQ notes.
 */
import { Extension } from "@tiptap/core";
import type { Node as PmNode } from "@tiptap/pm/model";
import { Plugin, PluginKey, type Transaction } from "@tiptap/pm/state";
import { AddMarkStep, RemoveMarkStep } from "@tiptap/pm/transform";
import { Decoration, DecorationSet } from "@tiptap/pm/view";
import { changedBlockRanges, type Range } from "./changed-ranges";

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

export type CjkMark = { offset: number; length: number; kind: "space" | "trim-end" | "trim-start" };

/**
 * The marks one run of text gets, by UTF-16 offset and length (a character
 * past the BMP, such as an Extension B ideograph, is two units): `space` on an
 * ideograph or alphanumeric followed directly by the other, and the
 * punctuation trims above. With `autospace` false the spaces are left to CSS.
 */
export function cjkMarks(text: string, autospace: boolean): CjkMark[] {
  const chars: { offset: number; char: string }[] = [];
  for (let offset = 0; offset < text.length;) {
    const char = String.fromCodePoint(text.codePointAt(offset)!);
    chars.push({ offset, char });
    offset += char.length;
  }
  const marks: CjkMark[] = [];
  for (let index = 0; index + 1 < chars.length; index += 1) {
    const { offset, char } = chars[index]!;
    const after = chars[index + 1]!;
    const next = after.char;
    if (char === BREAK || next === BREAK) continue;
    if (autospace && ((isIdeograph(char) && isAlphanumeric(next)) || (isAlphanumeric(char) && isIdeograph(next)))) {
      marks.push({ offset, length: char.length, kind: "space" });
    }
    if (CLOSING.has(char) && (CLOSING.has(next) || MIDDLE_DOT.has(next))) marks.push({ offset, length: 1, kind: "trim-end" });
    if (OPENING.has(next) && (OPENING.has(char) || CLOSING.has(char) || MIDDLE_DOT.has(char))) marks.push({ offset: after.offset, length: 1, kind: "trim-start" });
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
      decorations.push(Decoration.inline(at, at + mark.length, { class: CLASSES[mark.kind] }));
    }
    return false;
  });
  return decorations;
}

/**
 * What a transaction changed, as whole top-level blocks: its replaced ranges,
 * and the ranges its mark steps covered (inline code toggled on or off moves
 * text in or out of a run, and a mark step maps no range).
 */
function touchedRanges(transaction: Transaction): Range[] {
  const { doc, mapping } = transaction;
  const ranges = changedBlockRanges(transaction);
  transaction.steps.forEach((step, index) => {
    if (!(step instanceof AddMarkStep || step instanceof RemoveMarkStep)) return;
    const rest = mapping.slice(index + 1);
    ranges.push(topLevel(doc, rest.map(step.from, -1), rest.map(step.to, 1)));
  });
  return ranges;
}

function topLevel(doc: PmNode, from: number, to: number): Range {
  const size = doc.content.size;
  const start = doc.resolve(Math.min(from, size));
  const end = doc.resolve(Math.min(Math.max(to, from), size));
  return { from: start.depth > 0 ? start.before(1) : start.pos, to: end.depth > 0 ? end.after(1) : end.pos };
}

/** Whether this WebKit spaces CJK and Latin itself. */
const cssAutospace = () => typeof CSS !== "undefined" && typeof CSS.supports === "function" && CSS.supports("text-autospace", "normal");

/**
 * The drawn marks, and the ranges an IME composition changed and that wait
 * for it to end: Pinyin or romaji puts Latin letters in the text while it
 * composes, and a mark appearing beside them would redraw the text the IME
 * is editing (and move it) on every key.
 */
type CjkState = { decorations: DecorationSet; pending: Range[] };

const cjkKey = new PluginKey<CjkState>("latticeCjkSpacing");
const FLUSH = "flush";

type CjkSpacingOptions = { enabled: () => boolean; cssAutospace: () => boolean };

/** Off unless the host turns it on: the native app's editor does, the classic app does not. */
export const CjkSpacing = Extension.create<CjkSpacingOptions>({
  name: "latticeCjkSpacing",
  addOptions: () => ({ enabled: () => false, cssAutospace }),
  addProseMirrorPlugins() {
    if (!this.options.enabled()) return [];
    const autospace = !this.options.cssAutospace();
    return [new Plugin<CjkState>({
      key: cjkKey,
      state: {
        init: (_config, state) => ({
          decorations: DecorationSet.create(state.doc, decorationsBetween(state.doc, 0, state.doc.content.size, autospace)),
          pending: [],
        }),
        apply: (transaction, current) => {
          const flush = transaction.getMeta(cjkKey) === FLUSH;
          // A composition's late commit can queue ranges after the flush; the next transaction of any kind draws them.
          if (!transaction.docChanged && !flush && !current.pending.length) return current;
          const { doc, mapping } = transaction;
          let decorations = current.decorations.map(mapping, doc);
          const ranges = [
            ...current.pending.map((range) => ({ from: mapping.map(range.from, -1), to: mapping.map(range.to, 1) })),
            ...(transaction.docChanged ? touchedRanges(transaction) : []),
          ];
          if (transaction.getMeta("composition") != null && !flush) return { decorations, pending: ranges };
          for (const range of ranges) {
            const { from, to } = topLevel(doc, range.from, range.to);
            decorations = decorations.remove(decorations.find(from, to)).add(doc, decorationsBetween(doc, from, to, autospace));
          }
          return { decorations, pending: [] };
        },
      },
      props: {
        decorations: (state) => cjkKey.getState(state)?.decorations,
        attributes: { "data-cjk-spacing": autospace ? "drawn" : "css" },
        handleDOMEvents: {
          // WebKit can commit the composition just after compositionend, and
          // prosemirror-view tags changes as composition for 20 ms more.
          compositionend: (view) => {
            setTimeout(() => {
              if (view.isDestroyed || view.composing || !cjkKey.getState(view.state)?.pending.length) return;
              view.dispatch(view.state.tr.setMeta(cjkKey, FLUSH));
            }, 40);
            return false;
          },
        },
      },
    })];
  },
});
