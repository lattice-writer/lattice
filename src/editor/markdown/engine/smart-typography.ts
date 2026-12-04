/**
 * Smart typography, opt-in (Settings › Editor & builds › Smart punctuation):
 * text typed in the visual Markdown editor takes its typographic form as it
 * is typed.
 *
 * - `--` becomes an en dash, and a hyphen typed after an en dash makes it an em
 *   dash (`---`); dashes at the start of a block stay hyphens, so `---` there
 *   still makes a rule and `- ` a list.
 * - `...` becomes an ellipsis.
 * - Straight quotes curl: opening at the start of a block or after a space or
 *   an opening bracket or dash, closing (or an apostrophe) anywhere else.
 *
 * Only typed text: input rules never see a paste or a drop, and never run
 * while an IME composes. Tiptap's input rules skip code blocks and inline
 * code, and text still becoming syntax stays as typed too: inline code or
 * math whose closing `` ` `` or `$` is not typed yet (a `$` before a digit is a
 * price), a link's destination, a `[[wiki link]]` and a URL. Backspace right after a
 * change types the plain characters back, and typing on from there keeps
 * them plain.
 *
 * Clean implementation for Lattice.
 */
import { Extension, InputRule } from "@tiptap/core";

/** Characters after which a quote opens. */
const OPENS_AFTER = /[\s([{<“‘«—–\-：，、。；！？（「『【《]/u;
/** Chinese, Japanese and Korean text, where a quote's direction comes from the quotes before it. */
const CJK = /[\p{sc=Han}\p{sc=Hiragana}\p{sc=Katakana}\p{sc=Hangul}　-〿＀-￯]/u;
/** What Tiptap reads for an inline node before the caret. */
// eslint-disable-next-line lingui/no-unlocalized-strings -- Tiptap's placeholder text, not interface copy
const LEAF = "%leaf%";

/** Whether an unescaped delimiter before the caret is still open: inline code or math being typed. */
function openDelimiter(before: string): boolean {
  let code = false;
  let math = false;
  for (let index = 0; index < before.length; index += 1) {
    const char = before[index];
    if (char === "\\") index += 1;
    else if (char === "`") code = !code;
    else if (char === "$" && !code) {
      if (before[index + 1] === "$") index += 1;
      else if (/\d/.test(before[index + 1] ?? "")) continue;
      math = !math;
    }
  }
  return code || math;
}

/** Whether the caret is in a link's destination, an unclosed wiki link or a URL. */
function inLinkTarget(before: string): boolean {
  if (/\]\([^)\s]*$/.test(before)) return true;
  if (before.lastIndexOf("[[") > before.lastIndexOf("]]")) return true;
  const word = before.slice(before.search(/\S*$/));
  return word.includes("://") || word.startsWith("www.") || word.startsWith("<");
}

/**
 * Whether a quote typed after `before` opens: at the start of a block, after
 * a space, an opening mark or a dash, or after emphasis markers that follow
 * one; after CJK text, when every earlier quote of its kind is closed.
 */
function opens(before: string, open: string, close: string): boolean {
  const text = before.endsWith(LEAF) ? before.slice(0, -LEAF.length) + " " : before;
  const bare = text.replace(/[*_~]+$/u, "");
  const last = bare.at(-1);
  if (last === undefined || OPENS_AFTER.test(last)) return true;
  if (bare !== text || !CJK.test(last)) return false;
  return text.split(open).length <= text.split(close).length;
}

/**
 * A rule replacing what `find` matched (the typed character and those before
 * it that it absorbs) with what `replace` returns for the text before the
 * match, or leaving the text alone when it returns null.
 */
function rule(enabled: () => boolean, find: RegExp, replace: (before: string) => string | null): InputRule {
  return new InputRule({
    find,
    handler: ({ state, range, match }) => {
      const before = (match.input ?? "").slice(0, match.index);
      const replacement = enabled() && !openDelimiter(before) && !inLinkTarget(before) ? replace(before) : null;
      if (replacement == null) return null;
      state.tr.insertText(replacement, range.from, range.to);
      return undefined;
    },
  });
}

/** Typed dashes, ellipses and quotes in their typographic form, when `enabled` says so. */
export const SmartTypography = Extension.create<{ enabled: () => boolean }>({
  name: "latticeSmartTypography",
  addOptions: () => ({ enabled: () => false }),
  addInputRules() {
    const { enabled } = this.options;
    const atBlockStart = (before: string) => /^[-–—]*$/u.test(before);
    return [
      rule(enabled, /–-$/u, (before) => (atBlockStart(before) ? null : "—")),
      // A third hyphen after Backspace gave `--` back keeps them all.
      rule(enabled, /--$/u, (before) => (atBlockStart(before) || before.endsWith("<!") || before.endsWith("-") ? null : "–")),
      rule(enabled, /\.\.\.$/u, (before) => (before.endsWith(".") ? null : "…")),
      rule(enabled, /"$/u, (before) => (opens(before, "“", "”") ? "“" : "”")),
      rule(enabled, /'$/u, (before) => (opens(before, "‘", "’") ? "‘" : "’")),
    ];
  },
});
