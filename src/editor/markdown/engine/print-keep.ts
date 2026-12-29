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
 * A picture given a width (`<img width="80%">`) escapes the print's image
 * height cap, and one taller than a page is cut across two. A heading can only
 * keep a picture it shares a page with, so one that follows a heading is
 * narrowed to that cap here; any other is narrowed only as far as a page
 * needs (fitPages), which leaves a picture that already fits as it was.
 *
 * An HTML block's pictures are in its shadow root, out of reach of the print's
 * selectors and style sheet, so they are found and narrowed on the element.
 */

/** Blocks print-view.css keeps whole on a page. */
const WHOLE = ".lx-md-figure, .lx-md-image, .lx-md-math-block, .lx-md-mermaid";

/** Lines of text a heading keeps with it when what follows can break. */
const LINES = 3;

/**
 * The most room a heading asks for, in CSS px: a 720 px image (the print's
 * image height cap) and its gap, and less than a Letter page's text height
 * (866 px) less a heading, so the heading always fits whole.
 */
const MOST = 760;

/**
 * The tallest a picture prints, in CSS px of the 640 px copy: under the text
 * height of a Letter page, the shortest there is (690 pt, at 510 pt for the
 * copy's width: 866 px), less the space a block leaves above its picture at
 * the top of a page (an HTML block's is the widest). A4 holds 960 px, and a
 * narrower page shrinks the whole print (print-view.css), so it holds more
 * still.
 */
const PAGE = 830;

/** The print's blocks, whose headings the rules reach by place. */
const SURFACE = ".lx-md-editor.lx-md-print .lx-md-surface";

/**
 * The narrowing that holds `picture` to `cap` high, and the height it takes
 * off; null when it is within it.
 */
function capped(picture: Element | null, cap: number): { width: number; cut: number } | null {
  const box = picture?.getBoundingClientRect();
  if (!box || !(box.height > cap + 1)) return null;
  return { width: Math.floor(box.width * cap / box.height), cut: box.height - cap };
}

/**
 * Narrow every picture of `surface` that is taller than a page, those in HTML
 * blocks' shadow roots included. A figure right after a top-level heading is
 * keepWithNext's, which holds it lower.
 */
export function fitPages(surface: HTMLElement): void {
  const drawn = Array.from(surface.querySelectorAll(".lx-md-html-surface"))
    .flatMap((html) => Array.from(html.shadowRoot?.querySelectorAll("img") ?? []));
  for (const picture of [...surface.querySelectorAll<HTMLElement>(".lx-md-image"), ...drawn]) {
    if (picture.closest(".lx-md-surface > :is(h1, h2, h3, h4, h5, h6) + .lx-md-figure")) continue;
    const narrow = capped(picture, PAGE);
    if (narrow) picture.style.maxWidth = `${narrow.width}px`;
  }
}

/** The narrowest a formula in a table cell is shrunk to, in CSS px: about a cell's least width. */
const NARROWEST = 48;

/** A formula's KaTeX parts, its `\\tag` number aside. */
function formulaParts(formula: Element): HTMLElement[] {
  return Array.from(formula.querySelector(".katex-html")?.children ?? [])
    .filter((part): part is HTMLElement => !part.classList.contains("katex-tag"));
}

/**
 * Shrink `parts` until `measure` finds them no wider than `room`, and return
 * the width they end at. WebKit's text does not narrow exactly with its font
 * size, so a shrunk formula is measured again.
 */
function shrink(parts: HTMLElement[], room: number, measure: () => number): number {
  let size = 1;
  let width = 0;
  for (let tries = 0; tries < 3 && room > 0; tries += 1) {
    width = measure();
    if (!(width > room + 1)) break;
    // Rounded down, so the last part does not wrap for a fraction of a pixel.
    size = Math.floor(size * room / width * 1000) / 1000;
    for (const part of parts) part.style.fontSize = `${size}em`;
  }
  return width;
}

/**
 * Shrink every formula of `surface` that is wider than its column: paper
 * cannot scroll, so what is past the column is cut off. A display formula's
 * `\\tag` number keeps its size, and drops to a line of its own when the two no
 * longer share one, which is marked for the formula to stay centred above it
 * (katex-tags.css). It is measured by its parts, on screen, where it is still
 * one line: KaTeX's own boxes are only as wide as the column. An inline
 * formula wraps between its parts, so only its widest part has to fit; one in
 * a table is `fitCells`'s.
 */
export function fitFormulas(surface: HTMLElement): void {
  for (const formula of surface.querySelectorAll(".lx-md-math")) {
    if (formula.closest("table") || formula.querySelector(".katex-display")) continue;
    const parts = formulaParts(formula);
    const room = formula.closest("p, h1, h2, h3, h4, h5, h6, li, div")?.clientWidth ?? 0;
    shrink(parts, room, () => Math.max(0, ...parts.map((part) => part.getBoundingClientRect().width)));
  }
  for (const display of surface.querySelectorAll<HTMLElement>(".katex-display")) {
    const parts = formulaParts(display);
    const room = display.clientWidth;
    const width = shrink(parts, room, () => {
      const boxes = parts.map((part) => part.getBoundingClientRect()).filter((box) => box.width > 0);
      return Math.max(...boxes.map((box) => box.right)) - Math.min(...boxes.map((box) => box.left));
    });
    const number = display.querySelector<HTMLElement>(".katex-html > .katex-tag");
    if (!number) continue;
    // Not flexed, it is as wide as what it says; flexed, it also holds free space.
    number.style.flex = "none";
    const needed = number.getBoundingClientRect().width;
    number.style.flex = "";
    number.parentElement?.classList.toggle("lx-number-below", width + needed > room);
  }
}

/**
 * Shrink the formulas in the table cells of `surface` as far as their table
 * needs to fit the page: a formula that cannot break widens its column, and
 * what a table puts past the page is cut off. The widest shrink first, to one
 * shared width. A table whose columns the writer sized keeps them, so there
 * each formula is held to its own cell.
 */
export function fitCells(surface: HTMLElement): void {
  for (const table of surface.querySelectorAll("table")) {
    const room = table.parentElement?.clientWidth ?? 0;
    const formulas = Array.from(table.querySelectorAll(".lx-md-math"), (formula) => {
      const parts = formulaParts(formula);
      // A formula that can break needs only the width of its widest part.
      const width = Math.max(0, ...parts.map((part) => part.getBoundingClientRect().width));
      return { parts, width, cell: formula.closest("th, td") };
    });
    const hold = (formula: (typeof formulas)[number], cap: number) => {
      const size = formula.width > cap ? `${Math.floor(cap / formula.width * 1000) / 1000}em` : "";
      for (const part of formula.parts) part.style.fontSize = size;
    };
    if (table.hasAttribute("data-sized")) {
      for (const formula of formulas) {
        if (!formula.cell) continue;
        const { paddingLeft, paddingRight } = getComputedStyle(formula.cell);
        const inside = formula.cell.clientWidth - (parseFloat(paddingLeft) || 0) - (parseFloat(paddingRight) || 0);
        if (inside > 0) hold(formula, inside);
      }
      continue;
    }
    const fits = (cap: number) => {
      for (const formula of formulas) hold(formula, cap);
      return table.getBoundingClientRect().width <= room + 1;
    };
    let widest = Math.max(0, ...formulas.map((formula) => formula.width));
    if (!room || !widest || fits(widest)) continue;
    let narrowest = NARROWEST;
    // Too wide for more than its formulas: shrinking them would not save it.
    if (!fits(narrowest)) {
      fits(widest);
      continue;
    }
    while (widest - narrowest > 2) {
      const cap = (widest + narrowest) / 2;
      if (fits(cap)) narrowest = cap;
      else widest = cap;
    }
    fits(narrowest);
  }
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
 * after it. A too-tall picture of an HTML block after one is narrowed in place.
 */
export function keepWithNext(surface: HTMLElement): string {
  const blocks = Array.from(surface.children);
  const lines = LINES * lineHeight(surface);
  const cap = parseFloat(getComputedStyle(surface).getPropertyValue("--lx-md-image-max-height"));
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
      const drawn = next.querySelector(".lx-md-html-surface")?.shadowRoot?.querySelector<HTMLElement>("img");
      const drawnBox = drawn?.getBoundingClientRect();
      if (drawn && drawnBox && drawnBox.top - after.top < lines) {
        const narrow = capped(drawn, cap);
        if (narrow) drawn.style.maxWidth = `${narrow.width}px`;
        // Never less than the lines: a badge or logo may be all that starts there.
        keep = Math.max(keep, drawnBox.bottom - after.top - (narrow?.cut ?? 0));
      }
      const narrow = next.matches(".lx-md-figure") ? capped(next.querySelector(".lx-md-image"), cap) : null;
      if (narrow) {
        keep -= narrow.cut;
        // A ceiling, not a width: the views set widths inline, and the frame
        // and image inside follow their wrapper's.
        // eslint-disable-next-line lingui/no-unlocalized-strings -- a CSS rule, never shown
        rules.push(`${SURFACE} > :nth-child(${index + 2}) .lx-md-image { max-width: ${narrow.width}px; }`);
      }
    }
    const room = Math.round(Math.min(MOST, after.top - box.bottom + keep));
    keeps.set(heading, box.height + room);
    // eslint-disable-next-line lingui/no-unlocalized-strings -- a CSS rule, never shown
    rules.push(`${SURFACE} > :nth-child(${index + 1}) { --lx-md-keep: ${room}px; }`);
  }
  return rules.reverse().join("\n");
}
