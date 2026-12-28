import { describe, expect, it } from "vitest";
import { iframeSize, resizeIframe } from "./iframe-source";

// Rule, from the ask that an embedded page resizes like an image and its new size goes into the file: setting a size on
// an iframe's source changes the width and height written there and no other byte, a browser reads exactly the size set
// from the result, and a side that was not set keeps its size.
//
// Bounded check: every pair of the width and height spellings below, both orders, with the other attributes before,
// between and after them, every ending, and every kind of new size. The expected source is put together from the same
// typed parts with the new values in them, never read from the code; a browser's reading is the one jsdom's parser gives.

type Side = "width" | "height";
type Spelling = {
  /** The attribute, with the space before it; `size` stands for its value once resized. */
  attribute?: { before: string; after: (size: string) => string };
  /** The declaration in the tag's style, likewise. */
  declaration?: { before: string; after: (size: string) => string };
  /** The size a browser gives the side: pixels, a share of the line, or its own (null). */
  reads: string | null;
};

const spellings = (side: Side, pixels: number): Spelling[] => [
  { reads: null },
  { reads: `${pixels}px`, attribute: { before: ` ${side}="${pixels}"`, after: (size) => ` ${side}="${size}"` } },
  { reads: `${pixels}px`, attribute: { before: `\n  ${side.toUpperCase()} = '${pixels}px'`, after: (size) => `\n  ${side.toUpperCase()} = "${size}"` } },
  { reads: `${pixels}px`, attribute: { before: ` ${side}=${pixels}`, after: (size) => ` ${side}="${size}"` } },
  { reads: "50%", attribute: { before: ` ${side}="50%"`, after: (size) => ` ${side}="${size}"` } },
  // Written for a component, not for HTML: a browser reads no number in it.
  { reads: null, attribute: { before: ` ${side}={${pixels}}`, after: (size) => ` ${side}="${size}"` } },
  { reads: null, attribute: { before: ` ${side}`, after: (size) => ` ${side}="${size}"` } },
  // The first of two attributes with one name counts.
  { reads: `${pixels}px`, attribute: { before: ` ${side}="${pixels}" ${side}="7"`, after: (size) => ` ${side}="${size}" ${side}="7"` } },
  { reads: `${pixels}px`, declaration: { before: `${side}: ${pixels}px`, after: (size) => `${side}: ${size}` } },
  // The style wins over the attribute, and its last declaration over the ones before it.
  {
    reads: `${pixels}px`,
    attribute: { before: ` ${side}="9"`, after: () => ` ${side}="9"` },
    declaration: { before: `${side}:5px;${side.toUpperCase()}:${pixels}px !important`, after: (size) => `${side}:5px;${side.toUpperCase()}:${size} !important` },
  },
];
const WIDTHS = spellings("width", 640);
const HEIGHTS = spellings("height", 380);
const ENDINGS = ["></iframe>", " />", ">\n</IFRAME >\n", ">Your browser shows no <b>frames</b>.</iframe>", ">"];
const NEW_SIZES = [{ width: 480, height: 285 }, { width: "100%", height: 412 }, { height: 200 }] as const;
const CASES = WIDTHS.length * HEIGHTS.length * 2 * ENDINGS.length * NEW_SIZES.length;

const attributeSize = (size: string) => size.replace("px", "");

function source(width: Spelling, height: Spelling, heightFirst: boolean, ending: string, set: { width?: string; height?: string } = {}): string {
  const attribute = (spelling: Spelling, size?: string) => (
    size === undefined ? spelling.attribute?.before : spelling.attribute?.after(attributeSize(size))
  ) ?? "";
  const declaration = (spelling: Spelling, size?: string) => (
    size === undefined ? spelling.declaration?.before : spelling.declaration?.after(size)
  );
  const added = (side: Side, spelling: Spelling, size?: string) => (
    size === undefined || spelling.attribute || spelling.declaration ? "" : ` ${side}="${attributeSize(size)}"`
  );
  const [first, second] = heightFirst
    ? [attribute(height, set.height), attribute(width, set.width)]
    : [attribute(width, set.width), attribute(height, set.height)];
  const style = ["border:0", declaration(width, set.width), "line-height: 2", declaration(height, set.height)].filter(Boolean).join(";");
  return `<iframe src="figures/cka-null.html?width=1" data-width="3"${first} title='height="2"'${second} style="${style}" allowfullscreen`
    + `${added("width", width, set.width)}${added("height", height, set.height)}${ending}`;
}

const template = document.createElement("template");

/** The width and height a browser gives the iframe in `html`, null for its own. */
function browserReads(html: string): (string | null)[] {
  // A template reads the tag as a page does; a document for each of these sources takes longer than a test may.
  template.innerHTML = html;
  const frame = template.content.querySelector("iframe")!;
  // jsdom drops a declaration whose name has capitals; a browser reads it as any other.
  frame.setAttribute("style", frame.getAttribute("style")!.replace(/[a-z-]+(?=\s*:)/gi, (name) => name.toLowerCase()));
  return (["width", "height"] as const).map((side) => {
    if (frame.style[side]) return frame.style[side];
    const number = /^\d+%?/.exec(frame.getAttribute(side) ?? "")?.[0];
    return number ? number.replace(/^\d+$/, "$&px") : null;
  });
}

describe("the size in an iframe's source", () => {
  it(`is the one set and nothing else changes, in each of ${CASES} cases`, () => {
    let checked = 0;
    for (const width of WIDTHS) for (const height of HEIGHTS) for (const heightFirst of [false, true]) for (const ending of ENDINGS) {
      const before = source(width, height, heightFirst, ending);
      const drawn = (reads: { width: string | null; height: string | null }) => ({
        width: reads.width ?? "300px",
        // A share of a height that nothing around the iframe sets is no height.
        height: reads.height?.endsWith("%") ? "auto" : reads.height ?? "auto",
        aspectRatio: undefined,
      });
      expect(browserReads(before), before).toEqual([width.reads, height.reads]);
      expect(iframeSize(before), before).toEqual(drawn({ width: width.reads, height: height.reads }));
      for (const size of NEW_SIZES) {
        const set = { width: "width" in size ? (size.width === "100%" ? "100%" : `${size.width}px`) : undefined, height: `${size.height}px` };
        const after = resizeIframe(before, size);
        expect(after, before).toBe(source(width, height, heightFirst, ending, set));
        expect(iframeSize(after), after).toEqual(drawn({ width: set.width ?? width.reads, height: set.height }));
        expect(browserReads(after), after).toEqual([set.width ?? width.reads, set.height]);
        checked += 1;
      }
    }
    expect(checked).toBe(CASES);
  });
});
