/* eslint-disable lingui/no-unlocalized-strings -- DOM selectors only. */

function isFirefoxEndOfContent(endOfContent: HTMLElement): boolean {
  return getComputedStyle(endOfContent).getPropertyValue("-moz-user-select") === "none";
}

/**
 * Park `.endOfContent` next to the moving end of the selection so WebKit cannot
 * jump the range across every glyph span on the page. See pdf.js #8092 / #9843.
 */
export function placeEndOfContentForRange(
  range: Range,
  previous: Range | null,
  layers: Map<HTMLElement, HTMLElement>,
): void {
  const sample = layers.values().next().value;
  if (!sample || isFirefoxEndOfContent(sample)) return;

  const modifyStart = Boolean(
    previous
    && (
      range.compareBoundaryPoints(Range.END_TO_END, previous) === 0
      || range.compareBoundaryPoints(Range.START_TO_END, previous) === 0
    ),
  );
  let anchor: Node | null = modifyStart ? range.startContainer : range.endContainer;
  const offset = modifyStart ? range.startOffset : range.endOffset;
  if (anchor.nodeType === Node.TEXT_NODE) {
    anchor = anchor.parentNode;
  } else if (!modifyStart && offset === 0) {
    // Range ends at the start of a node (Chrome/WebKit word-drag). Walk back
    // to the previous text-bearing element or we park the sentinel one node
    // too far and the selection grows to the whole page. pdf.js #19785.
    anchor = previousTextBearingNode(anchor);
  }
  if (!anchor || anchor.nodeType !== Node.ELEMENT_NODE) return;
  const parent = anchor.parentElement;
  const textLayer = parent?.closest<HTMLElement>(".textLayer");
  const endOfContent = textLayer ? layers.get(textLayer) : undefined;
  if (!parent || !textLayer || !endOfContent) return;
  endOfContent.style.width = textLayer.style.width;
  endOfContent.style.height = textLayer.style.height;
  parent.insertBefore(endOfContent, modifyStart ? anchor : anchor.nextSibling);
}

function previousTextBearingNode(node: Node): Node | null {
  let current: Node | null = node;
  while (current) {
    const sibling: ChildNode | null = current.previousSibling;
    if (sibling) {
      let candidate: Node = sibling;
      while (candidate.lastChild) candidate = candidate.lastChild;
      if ((candidate.textContent ?? "").length > 0) return candidate.nodeType === Node.ELEMENT_NODE
        ? candidate
        : candidate.parentNode;
      current = candidate;
    } else {
      current = current.parentNode;
    }
  }
  return null;
}

