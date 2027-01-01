/**
 * Which of the escapes the serializer's extensions ask for Lattice changes.
 */
import type { Options } from "mdast-util-to-markdown";
import type { unified } from "unified";

type Unsafe = NonNullable<Options["unsafe"]>[number];
type ToMarkdownExtension = Options & { extensions?: ToMarkdownExtension[] };

/**
 * The escapes GFM's serializer writes into bare URLs, `www.` hosts and email
 * addresses (`https\://`, `www\.`, `a\@b`). The parser links that text
 * after resolving escapes, so they never keep it plain; they only corrupt the
 * text the reader typed. Such text is written as is and reads back as a
 * literal autolink, which is the same reading (semantic-key.ts).
 */
const autolinkLiteralGuard = (pattern: Unsafe) => (
  (pattern.character === ":" && pattern.before === "[ps]")
  || (pattern.character === "." && pattern.before === "[Ww]")
  || (pattern.character === "@" && pattern.after === "[\\-.\\w]")
);

/**
 * remark-math gives its `$` an `after` of undefined, which the serializer takes
 * as a condition on the next character: a `$` before an escaped `*` went out
 * bare, and `$\*$` reads back as a formula.
 */
function unconditional(pattern: Unsafe): Unsafe {
  if (!("after" in pattern) || pattern.after !== undefined) return pattern;
  const { after: _after, ...rest } = pattern;
  return rest;
}

function withoutAutolinkGuards(extension: ToMarkdownExtension): ToMarkdownExtension {
  return {
    ...extension,
    ...(extension.unsafe ? { unsafe: extension.unsafe.filter((pattern) => !autolinkLiteralGuard(pattern)).map(unconditional) } : {}),
    ...(extension.extensions ? { extensions: extension.extensions.map(withoutAutolinkGuards) } : {}),
  };
}

/** Drop the autolink-literal escapes from the extensions registered before it. */
export function remarkPlainAutolinkLiterals(this: ReturnType<typeof unified>) {
  const data = this.data();
  data.toMarkdownExtensions = (data.toMarkdownExtensions ?? []).map((extension) => withoutAutolinkGuards(extension as ToMarkdownExtension));
}
