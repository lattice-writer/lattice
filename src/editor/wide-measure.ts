/**
 * A long line needs a looser line height: a frame whose text column holds 60 characters or more carries
 * `data-wide-measure`, and its stylesheet picks `--prose-wide-line-height` (styles/theme.css). Measured from the
 * text's own box, which the measure, the panel, the heading rail and the font size all move.
 */
const WIDE_EMS = 60;

/** Keep `frame` marked while `text`'s content box is wide, telling `changed` when the mark flips; returns how to stop. */
export function watchWideMeasure(text: Element, frame: Element, changed?: (wide: boolean) => void): () => void {
  if (typeof ResizeObserver === "undefined") return () => {};
  let next: number | null = null;
  const observer = new ResizeObserver(() => {
    if (next !== null) cancelAnimationFrame(next);
    // A frame later: changing the line height changes the observed box's height, which a change made
    // during the observation would report as a ResizeObserver loop.
    next = requestAnimationFrame(() => {
      next = null;
      const style = getComputedStyle(text);
      const width = text.clientWidth - Number.parseFloat(style.paddingLeft) - Number.parseFloat(style.paddingRight);
      // A hidden pane measures nothing; it keeps its mark until it is shown.
      if (!(width > 0)) return;
      const wide = width >= WIDE_EMS * Number.parseFloat(style.fontSize);
      if (wide === frame.hasAttribute("data-wide-measure")) return;
      frame.toggleAttribute("data-wide-measure", wide);
      changed?.(wide);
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
