/**
 * Keeping a printed heading on the page of what it heads (print-view.tsx).
 *
 * WebKit breaks a page after a heading whatever `break-after` says, so a
 * heading could end a page with its figure on the next. It does keep a box
 * with `break-inside: avoid` whole, so in print each heading carries room
 * below its text for the start of what follows (an `::after` block that gives
 * the room back with a negative margin, print-view.css): a heading whose room
 * does not fit moves to the next page with what it heads. The room is
 * measured here, on the print as laid out on screen, which is as wide as it
 * prints.
 *
 * A heading can only keep a picture it shares a page with. A picture given a
 * width (`<img width="80%">`) escapes the print's image height cap, so one
 * that follows a heading is narrowed to that cap here.
 */

/** Blocks print-view.css keeps whole on a page. */
const WHOLE = ".lx-md-figure, .lx-md-image, .lx-md-math-block, .lx-md-mermaid";

/** Lines of text a heading keeps with it when what follows can break. */
const LINES = 3;

/**
 * The most room a heading asks for, in CSS px: a 720 px image (the print's
 * image height cap) and its gap, and less than a Letter page's text height
 * (920 px) less a heading, so the heading always fits whole.
 */
const MOST = 760;

/** The print's blocks, whose headings the rules reach by place. */
const SURFACE = ".lx-md-editor.lx-md-print .lx-md-surface";

/**
 * The narrowing that holds `figure`'s picture to the print's image height cap
 * (`--lx-md-image-max-height`), and the height it takes off; null when the
 * picture is within it.
 */
function capped(figure: Element, surface: Element): { width: number; cut: number } | null {
  const box = figure.querySelector(".lx-md-image")?.getBoundingClientRect();
  const cap = parseFloat(getComputedStyle(surface).getPropertyValue("--lx-md-image-max-height"));
  if (!box || !(box.height > cap + 1)) return null;
  return { width: Math.floor(box.width * cap / box.height), cut: box.height - cap };
}

const isHeading = (element: Element) => /^H[1-6]$/.test(element.tagName);

function lineHeight(element: Element): number {
  const style = getComputedStyle(element);
  const line = parseFloat(style.lineHeight);
  return Number.isFinite(line) ? line : 1.5 * parseFloat(style.fontSize);
}

/**
 * Rules giving each top-level heading of `surface` its room
 * (`--lx-md-keep`) and narrowing a too-tall picture after one, as a style
 * sheet's text for the print to wear; empty when no heading has anything
 * after it.
 */
export function keepWithNext(surface: HTMLElement): string {
  const blocks = Array.from(surface.children);
  const lines = LINES * lineHeight(surface);
  // What a heading must keep with it, by block: a heading's keep is its own
  // text and room, so headings are measured from the last up.
  const keeps = new Map<Element, number>();
  const rules: string[] = [];
  for (let index = blocks.length - 1; index >= 0; index -= 1) {
    const heading = blocks[index];
    const next = blocks[index + 1];
    if (!isHeading(heading) || !next) continue;
    const box = heading.getBoundingClientRect();
    const after = next.getBoundingClientRect();
    let keep = keeps.get(next);
    if (keep === undefined) {
      const whole = next.matches(WHOLE) ? next : next.querySelector(WHOLE);
      const wholeBox = whole?.getBoundingClientRect();
      // A whole block that starts within the first lines is kept to its end.
      keep = wholeBox && wholeBox.top - after.top < lines
        ? wholeBox.bottom - after.top
        : Math.min(after.height, lines);
      const narrow = next.matches(".lx-md-figure") ? capped(next, surface) : null;
      if (narrow) {
        keep -= narrow.cut;
        const picture = `${SURFACE} > :nth-child(${index + 2}) .lx-md-image`;
        // The views set their widths inline.
        // eslint-disable-next-line lingui/no-unlocalized-strings -- CSS rules, never shown
        rules.push(`${picture} { width: ${narrow.width}px !important; }\n${picture}-frame { width: 100% !important; }`);
      }
    }
    const room = Math.round(Math.min(MOST, after.top - box.bottom + keep));
    keeps.set(heading, box.height + room);
    // eslint-disable-next-line lingui/no-unlocalized-strings -- a CSS rule, never shown
    rules.push(`${SURFACE} > :nth-child(${index + 1}) { --lx-md-keep: ${room}px; }`);
  }
  return rules.reverse().join("\n");
}
