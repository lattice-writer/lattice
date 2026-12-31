/**
 * Writing strikethrough so it reads back as strikethrough.
 *
 * A `~~` run beside punctuation on its inner side does not close against a
 * letter on its outer side (`~~好。~~后` is literal tildes), so that letter is
 * written as a character reference, as mdast-util-to-markdown does for bold
 * and italic. Its own strikethrough handler does not.
 */
import type { Nodes, Parents, Text } from "mdast";
import type { Info, State } from "mdast-util-to-markdown";

declare module "mdast-util-to-markdown" {
  // The construct the GFM extension names; its own declaration of it is not a direct dependency.
  interface ConstructNameMap {
    strikethrough: "strikethrough";
  }
}

type Side = "space" | "punctuation" | "letter";

/** CommonMark's three classes of character beside a delimiter run. */
export function side(character: string): Side {
  if (/^\s$/u.test(character)) return "space";
  // Half of a surrogate pair is all that is known of the character before or
  // after the run; counted as punctuation it is never encoded, which would
  // tear the pair apart.
  return /^[\p{P}\p{S}\p{Cs}]$/u.test(character) ? "punctuation" : "letter";
}

/** Which of the two characters at one edge of the run need a reference for the run to hold. */
function edge(outer: string, inner: string) {
  const outside = side(outer);
  const inside = side(inner);
  return {
    inside: inside === "space",
    outside: (outside === "letter" && inside !== "letter") || (outside === "space" && inside === "space"),
  };
}

// eslint-disable-next-line lingui/no-unlocalized-strings -- a Markdown character reference
export const reference = (character: string) => `&#x${character.codePointAt(0)!.toString(16).toUpperCase()};`;

/** Whether the run `node` shows the text beside it something other than a letter at that edge. */
function strikesPunctuation(node: Nodes | undefined, end: "first" | "last"): boolean {
  if (node?.type !== "delete") return false;
  let inner: Nodes = node;
  while ("children" in inner && inner.children.length) inner = inner.children.at(end === "first" ? 0 : -1)!;
  const character = inner.type === "text" ? Array.from(inner.value).at(end === "first" ? 0 : -1) : undefined;
  return character == null || side(character) !== "letter";
}

/**
 * `text` as written, with a character outside the BMP beside a struck run as a
 * reference. The parser reads half of one as a letter, and the run's own writer
 * sees only that half.
 */
export function besideStrikethrough(written: string, node: Text, parent: Parents | undefined): string {
  const siblings: Nodes[] = parent?.children ?? [];
  const index = siblings.indexOf(node);
  let result = written;
  const head = result.codePointAt(0) ?? 0;
  if (head > 0xffff && strikesPunctuation(siblings[index - 1], "last")) result = reference(String.fromCodePoint(head)) + result.slice(2);
  const tail = Array.from(result.slice(-2)).at(-1) ?? "";
  if (tail.length === 2 && strikesPunctuation(siblings[index + 1], "first")) result = result.slice(0, -2) + reference(tail);
  return result;
}

export function writeStrikethrough(node: Parents, state: State, info: Info, marker: "~" | "~~"): string {
  const exit = state.enter("strikethrough");
  let between = state.containerPhrasing(node, { ...info, before: marker, after: "~" });
  exit();
  // By code point: a reference to half a surrogate pair is not the character.
  const head = Array.from(between.slice(0, 2))[0] ?? "";
  const open = edge(info.before.slice(-1), head);
  if (open.inside) between = reference(head) + between.slice(head.length);
  const tail = Array.from(between.slice(-2)).at(-1) ?? "";
  const close = edge(info.after.charAt(0), tail);
  if (close.inside) between = between.slice(0, -tail.length) + reference(tail);
  // The serializer's own slot for "encode the neighbours too".
  state.attentionEncodeSurroundingInfo = { before: open.outside, after: close.outside };
  return marker + between + marker;
}
