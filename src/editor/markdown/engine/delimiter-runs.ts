/**
 * Bold and italic that meet with no text between them share one run of
 * asterisks (`**a***c*`), which CommonMark pairs by the characters around it
 * and by its length, so it often reads back as literal asterisks. A block that
 * would hold such a run writes its italic with `_` instead: the two characters
 * never make one run, and `_` only needs no letter on its outer side.
 */
import type { Nodes, Parents, Root, Text } from "mdast";
import { besideStrikethrough, reference, side } from "./strikethrough-syntax";

type Attention = Extract<Nodes, { type: "strong" | "emphasis" }>;
type Marked = { data?: { lattice?: { marker?: string } } };
type Delimiter = { node: Attention; marker: string; opens: boolean };
/** What the written text holds in order: a delimiter, a text node, or other syntax, which reads as punctuation. */
type Token = Delimiter | Text | null;

const heads = new WeakSet<Text>();
const tails = new WeakSet<Text>();

const isDelimiter = (token: Token): token is Delimiter => token !== null && "opens" in token;
const isText = (token: Token): token is Text => token !== null && !isDelimiter(token);

const markerOf = (node: Attention) => (node as Marked).data?.lattice?.marker?.charAt(0) || "*";

function tokenize(node: Nodes, tokens: Token[]) {
  if (node.type === "text") {
    if (node.value) tokens.push(node);
    return;
  }
  const attention = node.type === "strong" || node.type === "emphasis" ? node : null;
  const marker = attention ? markerOf(attention) : "";
  tokens.push(attention ? { node: attention, marker, opens: true } : null);
  if (!("children" in node)) return;
  for (const child of node.children) tokenize(child, tokens);
  tokens.push(attention ? { node: attention, marker, opens: false } : null);
}

/** Whether an italic delimiter touches another delimiter of the same character. */
function shareRun(tokens: readonly Token[]): boolean {
  return tokens.some((token, index) => {
    const next = tokens[index + 1] ?? null;
    return isDelimiter(token) && isDelimiter(next) && token.marker === next.marker
      && (token.node.type === "emphasis" || next.node.type === "emphasis");
  });
}

const isLetter = (character: string | undefined) => character !== undefined && side(character) === "letter";

function markBlock(block: Parents) {
  const tokens: Token[] = [];
  for (const child of block.children) tokenize(child, tokens);
  if (!shareRun(tokens)) return;
  tokens.forEach((token, index) => {
    if (!isDelimiter(token)) return;
    const italic = token.node.type === "emphasis";
    const data = ((token.node as Marked).data ??= {});
    data.lattice = { ...data.lattice, marker: italic ? "_" : "**" };
    if (!italic) return;
    // The letter outside an underscore: before the opening one, after the closing one.
    const outer = tokens[index + (token.opens ? -1 : 1)] ?? null;
    if (!isText(outer)) return;
    const characters = Array.from(outer.value);
    if (token.opens && isLetter(characters.at(-1))) tails.add(outer);
    if (!token.opens && isLetter(characters[0])) heads.add(outer);
  });
}

function markDelimiterRuns(tree: Root | Parents) {
  if (tree.type === "paragraph" || tree.type === "heading" || tree.type === "tableCell") {
    markBlock(tree);
    return;
  }
  for (const child of tree.children) if ("children" in child) markDelimiterRuns(child as Parents);
}

/** In safe mode verbatim inline source is written as `html`, with the serializer's own line-start guard. */
function asHtml(node: { type: string; children?: unknown[] }) {
  if (node.type === "latticeRaw") node.type = "html";
  for (const child of (node.children ?? []) as (typeof node)[]) asHtml(child);
}

/** Ready `tree` for the safe style: raw inline source as `html`, then each block's delimiters. */
export function prepareSafeTree(tree: Root) {
  asHtml(tree);
  markDelimiterRuns(tree);
}

/** `written`, the text of `node`, with the letters its neighbouring delimiters need as references. */
export function besideDelimiters(written: string, node: Text, parent: Parents | undefined): string {
  const characters = Array.from(besideStrikethrough(written, node, parent));
  // One letter may stand between two underscores, and is referenced once.
  const marked = new Set<number>();
  if (heads.has(node)) marked.add(0);
  if (tails.has(node)) marked.add(characters.length - 1);
  for (const index of marked) {
    if (!isLetter(characters[index])) continue;
    // A bare backslash before the letter would escape the reference instead.
    const slashes = /\\*$/.exec(characters.slice(0, index).join(""))![0].length;
    characters[index] = `${slashes % 2 ? "\\" : ""}${reference(characters[index]!)}`;
  }
  return characters.join("");
}
