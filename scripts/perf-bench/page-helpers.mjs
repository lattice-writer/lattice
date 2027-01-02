/** Page-side helpers, installed once per page load. `a >>> b` pierces a's shadow root. */
export const PAGE_HELPERS = String.raw`
window.__benchQuery = (selector) => {
  let scope = document;
  const parts = selector.split(" >>> ");
  for (let index = 0; index < parts.length; index += 1) {
    const found = scope.querySelector(parts[index]);
    if (!found) return null;
    if (index === parts.length - 1) return found;
    scope = found.shadowRoot;
    if (!scope) return null;
  }
  return null;
};
window.__benchRect = (selector) => {
  const element = window.__benchQuery(selector);
  if (!element) return null;
  element.scrollIntoView({ block: "nearest", inline: "nearest" });
  const rect = element.getBoundingClientRect();
  return rect.width && rect.height ? { x: rect.left + rect.width / 2, y: rect.top + rect.height / 2, left: rect.left, top: rect.top, width: rect.width, height: rect.height } : null;
};
// True when a click at (x, y) would land on an element matching the selector
// and not on something covering it, such as the picture the navigator animates
// a folder open with. Any match counts: the navigator also draws a sticky copy
// of an open folder's row over the original.
window.__benchHits = (selector, x, y) => {
  const element = window.__benchQuery(selector);
  const hit = element && element.getRootNode().elementFromPoint(x, y);
  return Boolean(hit && hit.closest(selector.split(" >>> ").pop()));
};
// The on-screen part of an element, without scrolling anything: where a wheel
// over a tall scroller or document actually lands.
window.__benchVisibleRect = (selector) => {
  const element = window.__benchQuery(selector);
  if (!element) return null;
  const rect = element.getBoundingClientRect();
  const left = Math.max(rect.left, 0);
  const top = Math.max(rect.top, 0);
  const right = Math.min(rect.right, innerWidth);
  const bottom = Math.min(rect.bottom, innerHeight);
  return right > left && bottom > top ? { x: (left + right) / 2, y: (top + bottom) / 2 } : null;
};
// True while an animation or transition is still carrying the element, or one
// of its ancestors, into place. A popup's entrance can hold its first frame for
// longer than two reads are apart, so equal rects alone do not mean it arrived.
window.__benchMoving = (selector) => {
  const element = window.__benchQuery(selector);
  return document.getAnimations().some((animation) => animation.playState === "running"
    && Number.isFinite(animation.effect?.getComputedTiming().endTime) && animation.effect.target?.contains(element));
};
window.__benchNextFrame = () => new Promise((resolve) => requestAnimationFrame(() => setTimeout(resolve, 0)));
// count ctrl-wheel notches at (x, y), one every intervalMs, timed in the
// page: see BenchDriver.zoomWheel.
window.__benchZoomWheel = (x, y, deltaY, count, intervalMs) => new Promise((resolve) => {
  let sent = 0;
  const notch = () => {
    document.elementFromPoint(x, y)?.dispatchEvent(new WheelEvent("wheel", { bubbles: true, cancelable: true, composed: true, ctrlKey: true, clientX: x, clientY: y, deltaY }));
    sent += 1;
    if (sent < count) setTimeout(notch, intervalMs);
    else resolve();
  };
  notch();
});
`;
