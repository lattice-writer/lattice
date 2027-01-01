/**
 * Bold, italic, strikethrough and highlight typed or pasted as Markdown. Tiptap's
 * own rules pair delimiters with spaces beside them, which turned `2 * 3 and 4 * 5`
 * into italic and dropped both asterisks; these convert only what the document
 * reader would read as that formatting.
 */
import { markInputRule, markPasteRule, type MarkConfig, type Range } from "@tiptap/core";
import type { EditorState } from "@tiptap/pm/state";
import type { MarkType } from "@tiptap/pm/model";
import { extendPhrasing } from "./inline-syntax";
import { parseMarkdownTree } from "./markdown-syntax";

type Reading = "strong" | "emphasis" | "delete" | "latticeHighlight";

/**
 * Whether `written`, opened after a space or a block's start and followed by
 * what stands after `range`, reads as `reading`: CommonMark decides by the
 * characters on both sides of each delimiter.
 */
function readsAs(state: EditorState, range: Range, written: string, reading: Reading): boolean {
  const $to = state.doc.resolve(range.to);
  const after = String.fromCodePoint(state.doc.textBetween(range.to, $to.end(), "\n", "\n").codePointAt(0) ?? 10);
  // The letter stands for the space or block start, and keeps a leading delimiter from opening a block.
  const source = `a ${written}${after}`;
  const [paragraph] = parseMarkdownTree(source).children;
  if (paragraph?.type !== "paragraph") return false;
  return extendPhrasing(paragraph.children, source).some((node) => (node.type as string) === reading
    && node.position?.start.offset === 2 && node.position.end.offset === 2 + written.length);
}

/**
 * A delimited run at the end of the text, its content neither starting nor
 * ending with a space: a rejected pair must not use up a later run's opener.
 */
function run(delimiter: string): string {
  const literal = delimiter.replaceAll("*", "\\*");
  const character = `\\${delimiter.charAt(0)}`;
  // eslint-disable-next-line lingui/no-unlocalized-strings -- a regular expression
  return `(?:^|\\s)(${literal}(?![\\s${character}])([^${character}]*[^\\s${character}])${literal})`;
}

export function typedMarks(reading: Reading, ...delimiters: string[]): Pick<MarkConfig, "addInputRules" | "addPasteRules"> {
  const gated = <Rule extends { handler: (props: never) => void | null }>(rule: Rule): Rule => {
    const handler = rule.handler as (props: { state: EditorState; range: Range; match: string[] }) => void | null;
    rule.handler = ((props: Parameters<typeof handler>[0]) => (readsAs(props.state, props.range, props.match[1]!, reading) ? handler(props) : null)) as Rule["handler"];
    return rule;
  };
  return {
    addInputRules(this: { type: MarkType }) {
      return delimiters.map((delimiter) => gated(markInputRule({ find: new RegExp(`${run(delimiter)}$`), type: this.type })));
    },
    addPasteRules(this: { type: MarkType }) {
      return delimiters.map((delimiter) => gated(markPasteRule({ find: new RegExp(run(delimiter), "g"), type: this.type })));
    },
  };
}
