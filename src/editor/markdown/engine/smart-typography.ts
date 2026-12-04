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
 * Only typed text: input rules never see a paste or a drop, and an IME
 * composition is left alone. Tiptap's input rules skip code blocks and inline
 * code; math and other inline nodes are atoms, and an unclosed `$` before the
 * caret (inline math still being typed) keeps every rule off. Backspace right
 * after a change types the plain characters back.
 *
 * Clean implementation for Lattice.
 */
import { Extension, InputRule } from "@tiptap/core";

/** Characters after which a quote opens. */
const OPENS_AFTER = /[\s([{<“‘«—–-]/u;

/** Whether the text before the caret leaves a `$` open: inline math being typed. */
function inOpenMath(before: string): boolean {
  let open = false;
  for (let index = 0; index < before.length; index += 1) {
    if (before[index] === "\\") index += 1;
    else if (before[index] === "$") open = !open;
  }
  return open;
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
      const replacement = enabled() && !inOpenMath(before) ? replace(before) : null;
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
      rule(enabled, /--$/u, (before) => (atBlockStart(before) || before.endsWith("<!") ? null : "–")),
      rule(enabled, /\.\.\.$/u, () => "…"),
      rule(enabled, /"$/u, (before) => (before === "" || OPENS_AFTER.test(before.at(-1)!) ? "“" : "”")),
      rule(enabled, /'$/u, (before) => (before === "" || OPENS_AFTER.test(before.at(-1)!) ? "‘" : "’")),
    ];
  },
});
