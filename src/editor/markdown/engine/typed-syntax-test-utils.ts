/**
 * For the checks that typing a syntax character escapes only that character:
 * the save of one typed character beside the file that holds it and no more
 * than one backslash.
 */
/* eslint-disable lingui/no-unlocalized-strings -- the Markdown of test documents, never interface text */
import { Transform } from "@tiptap/pm/transform";
import { engineSchema } from "./engine-schema";
import { openMarkdown, semanticKey, serializeMarkdown } from "./markdown-document";

const schema = engineSchema();

/** The characters that form syntax with another of their kind. */
export const DELIMITERS = ["*", "_", "`", "~", "=", "$", "[", "]"] as const;

/** What stands before and after a line in each kind of block that holds typed text outside a list. */
export const WRAPPERS: readonly (readonly [string, string])[] = [
  ["", "\n"],
  ["## ", "\n"],
  ["> ", "\n"],
  // As Lattice spells a table: an edited one takes that spacing (spec §11.14).
  ["| h |\n| :--- |\n| ", " |\n"],
  ["<Callout type=\"note\">\n\n", "\n\n</Callout>\n"],
];

function open(text: string) {
  const opened = openMarkdown(text, schema);
  if ("unavailable" in opened) throw new Error(opened.unavailable);
  return opened;
}

/**
 * `typed` put at `offset` of `line`, which `file` holds at `from`: what saving
 * wrote, and what it may write, which is the file with the character as it is,
 * or only where that reads as something else, behind one backslash. Typed into
 * a run of its own kind, any place in the run gives the same document. Null
 * where the editor does not show the line as plain text, or no such spelling
 * reads back as the editor then shows.
 */
export function saveTyped(file: string, from: number, line: string, offset: number, typed: string) {
  const { doc, baseline } = open(file);
  let at: number | null = null;
  doc.descendants((node, pos) => {
    if (node.isTextblock && node.textContent === line && node.children.every((child) => child.isText && !child.marks.length)) at ??= pos + 1 + offset;
  });
  if (at === null) return null;
  const edited = new Transform(doc).insert(at, schema.text(typed)).doc;
  const shown = semanticKey(edited.children);
  const after = line.slice(0, offset) + typed + line.slice(offset);
  const places = [...Array(line.length + 1).keys()].filter((place) => line.slice(0, place) + typed + line.slice(place) === after);
  for (const added of [typed, `\\${typed}`]) {
    const expected = places
      .map((place) => file.slice(0, from + place) + added + file.slice(from + place))
      .filter((candidate) => semanticKey(open(candidate).doc.children) === shown);
    if (!expected.length) continue;
    const saved = serializeMarkdown(edited, baseline).text;
    return { saved, expected, reads: semanticKey(open(saved).doc.children) === shown, line: after };
  }
  return null;
}
