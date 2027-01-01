/**
 * Writing bold, italic and strikethrough so each reads back as itself.
 *
 * A run beside punctuation on its inner side does not close against a letter
 * on its outer side (`~~好。~~后` is literal tildes), so that letter is written
 * as a character reference. mdast-util-to-markdown does this for bold and
 * italic by UTF-16 code unit, where half of an emoji reads as a letter, and
 * its strikethrough handler not at all. The writer here goes by code point.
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
  // tear the pair apart. `besideRuns` writes the whole character instead.
  return /^[\p{P}\p{S}\p{Cs}]$/u.test(character) ? "punctuation" : "letter";
}

/** Which of the two characters at one edge of the run need a reference for the run to hold. */
function edge(outer: string, inner: string, marker: string) {
  const outside = side(outer);
  const inside = side(inner);
  // `_` does not open or close between two letters, as `*` and `~` do.
  const within = marker === "_" && outside === "letter" && inside === "letter";
  return {
    inside: inside === "space" || within,
    outside: within || (outside === "letter" && inside !== "letter") || (outside === "space" && inside === "space"),
  };
}

// eslint-disable-next-line lingui/no-unlocalized-strings -- a Markdown character reference
export const reference = (character: string) => `&#x${character.codePointAt(0)!.toString(16).toUpperCase()};`;

/**
 * `character` as a reference to follow `before`, where an unpaired backslash
 * would escape the reference's `&` and leave its letters showing.
 */
export function referenceAfter(before: string, character: string): string {
  const slashes = /\\*$/.exec(before)![0].length;
  return `${slashes % 2 ? "\\" : ""}${reference(character)}`;
}

/** `written` with its last character, by code point, as a reference. */
export function referenceLast(written: string): string {
  const last = Array.from(written.slice(-2)).at(-1)!;
  const before = written.slice(0, -last.length);
  return before + referenceAfter(before, last);
}

/**
 * Whether the run `node` may be written with something other than a letter at
 * that edge: a nested run's delimiters, or the reference a nested run beside a
 * lone letter turns that letter into.
 */
function showsPunctuation(node: Nodes, end: "first" | "last"): boolean {
  const children: Nodes[] = "children" in node ? node.children : [];
  const [edgeChild, next] = end === "first" ? children : [children.at(-1), children.at(-2)];
  if (edgeChild?.type !== "text") return true;
  const characters = Array.from(edgeChild.value);
  const character = characters.at(end === "first" ? 0 : -1) ?? "";
  const nested = next?.type === "strong" || next?.type === "emphasis";
  return side(character) !== "letter" || (nested && characters.length === 1);
}

/** Whether `character`, outside the BMP and beside the run `node`, has to be a reference. */
function needsReference(character: string, node: Nodes | undefined, end: "first" | "last"): boolean {
  if (character.length !== 2) return false;
  // The strikethrough parser reads half of any such character as a letter; the
  // bold and italic one reads it whole, so an emoji is punctuation to it.
  if (node?.type === "delete") return showsPunctuation(node, end);
  return (node?.type === "strong" || node?.type === "emphasis") && side(character) === "letter" && showsPunctuation(node, end);
}

/**
 * `text` as written, with a character outside the BMP beside a run as a
 * reference where the run needs one: the run's own writer sees only half of it.
 */
export function besideRuns(written: string, node: Text, parent: Parents | undefined): string {
  const siblings: Nodes[] = parent?.children ?? [];
  const index = siblings.indexOf(node);
  let result = written;
  const head = Array.from(result.slice(0, 2))[0] ?? "";
  if (needsReference(head, siblings[index - 1], "last")) result = reference(head) + result.slice(head.length);
  const tail = Array.from(result.slice(-2)).at(-1) ?? "";
  if (needsReference(tail, siblings[index + 1], "first")) result = referenceLast(result);
  return result;
}

export function writeRun(node: Parents, state: State, info: Info, construct: "strong" | "emphasis" | "strikethrough", marker: string): string {
  const exit = state.enter(construct);
  let between = state.containerPhrasing(node, { ...info, before: marker, after: marker.charAt(0) });
  exit();
  // By code point: a reference to half a surrogate pair is not the character.
  const head = Array.from(between.slice(0, 2))[0] ?? "";
  const open = edge(info.before.slice(-1), head, marker.charAt(0));
  if (open.inside) between = reference(head) + between.slice(head.length);
  const tail = Array.from(between.slice(-2)).at(-1) ?? "";
  const close = edge(info.after.charAt(0), tail, marker.charAt(0));
  if (close.inside) between = referenceLast(between);
  // The serializer's own slot for "encode the neighbours too".
  state.attentionEncodeSurroundingInfo = { before: open.outside, after: close.outside };
  return marker + between + marker;
}
