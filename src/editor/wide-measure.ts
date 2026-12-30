/**
 * A long line needs a looser line height: a frame whose text column holds 60 characters or more carries
 * `data-wide-measure`, and its stylesheet picks `--prose-wide-line-height` (styles/theme.css). Measured from the
 * text's own box, which the measure, the panel, the heading rail and the font size all move.
 */
const WIDE_EMS = 60;

/** Keep `frame` marked while `text`'s content box is wide; returns how to stop. */
export function watchWideMeasure(text: Element, frame: Element): () => void {
  if (typeof ResizeObserver === "undefined") return () => {};
  let next: number | null = null;
  const observer = new ResizeObserver(([entry]) => {
    const { width } = entry!.contentRect;
    if (next !== null) cancelAnimationFrame(next);
    // A hidden pane measures zero; it keeps its mark until it is shown.
    if (!width) return;
    // A frame later: changing the line height changes the observed box's height, which a change made
    // during the observation would report as a ResizeObserver loop.
    next = requestAnimationFrame(() => {
      next = null;
      const wide = width >= WIDE_EMS * Number.parseFloat(getComputedStyle(text).fontSize);
      if (wide === frame.hasAttribute("data-wide-measure")) return;
      frame.toggleAttribute("data-wide-measure", wide);
      // Editors keep the line heights they measured and measure again on a resize.
      window.dispatchEvent(new Event("resize"));
    });
  });
  observer.observe(text);
  return () => {
    observer.disconnect();
    if (next !== null) cancelAnimationFrame(next);
  };
}
