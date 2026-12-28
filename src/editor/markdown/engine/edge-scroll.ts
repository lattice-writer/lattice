/** How near the pane's top or bottom edge a dragging pointer scrolls the page, in px. */
const SCROLL_EDGE = 48;
/** The fastest the page scrolls under a drag, at the very edge, in px a frame. */
const SCROLL_STEP = 18;

/** How far the page scrolls this frame for a drag at height `y`: towards the edge it is near, faster the nearer. */
export function edgeScrollStep(scroller: HTMLElement | null | undefined, y: number): number {
  if (!scroller) return 0;
  const pane = scroller.getBoundingClientRect();
  const above = pane.top + SCROLL_EDGE - y;
  const below = y - (pane.bottom - SCROLL_EDGE);
  if (above > 0) return -Math.ceil(SCROLL_STEP * Math.min(1, above / SCROLL_EDGE));
  if (below > 0) return Math.ceil(SCROLL_STEP * Math.min(1, below / SCROLL_EDGE));
  return 0;
}
