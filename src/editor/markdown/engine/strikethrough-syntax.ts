/**
 * Writing strikethrough so it reads back as strikethrough.
 *
 * A `~~` run beside punctuation on its inner side does not close against a
 * letter on its outer side (`~~好。~~后` is literal tildes), so that letter is
 * written as a character reference, as mdast-util-to-markdown does for bold
 * and italic. Its own strikethrough handler does not.
 */
import type { Parents } from "mdast";
import type { Info, State } from "mdast-util-to-markdown";

declare module "mdast-util-to-markdown" {
  // The construct the GFM extension names; its own declaration of it is not a direct dependency.
  interface ConstructNameMap {
    strikethrough: "strikethrough";
  }
}

type Side = "space" | "punctuation" | "letter";

/** CommonMark's three classes of character beside a delimiter run. */
function side(character: string): Side {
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
const reference = (character: string) => `&#x${character.codePointAt(0)!.toString(16).toUpperCase()};`;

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
