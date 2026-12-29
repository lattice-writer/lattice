// What Lattice adds to the Agent's Synara page from outside, so that the pinned
// fork stays as it is: both apps inject this file into the frames of their web
// view before the frame's own scripts run (`gpui/.../agent/surface.rs`,
// `src-tauri/src/agent_frame.rs`). A classic script, not a module. It does
// nothing until Synara has marked its document as embedded.
(() => {
  const embedded = () => document.documentElement.dataset.synaraEmbed === "true";

  // Synara outlines a selection by spreading each box it measures
  // (`embedSelection.ts`, `outline`). A DOMRect has its sides on its prototype,
  // so an inline formula's box spreads to nothing, the outline's alignment loop
  // never ends on the NaNs, and the whole page hangs. Hand out own properties.
  const measure = Element.prototype.getBoundingClientRect;
  Element.prototype.getBoundingClientRect = function () {
    const rect = measure.call(this);
    if (!this.classList.contains("katex") || !embedded()) return rect;
    const { x, y, width, height, top, right, bottom, left } = rect;
    return { x, y, width, height, top, right, bottom, left };
  };

  // Copying a formula gives its TeX, delimited as the visual Markdown editor
  // copies it, not the glyphs KaTeX drew.
  const TEX = 'annotation[encoding="application/x-tex"]';

  function selects(range, formula) {
    if (!range.intersectsNode(formula)) return false;
    // A range that only touches the formula's edge takes nothing of it.
    const part = document.createRange();
    part.selectNodeContents(formula);
    if (part.compareBoundaryPoints(Range.START_TO_START, range) < 0) part.setStart(range.startContainer, range.startOffset);
    if (part.compareBoundaryPoints(Range.END_TO_END, range) > 0) part.setEnd(range.endContainer, range.endOffset);
    return part.toString() !== "";
  }

  document.addEventListener("copy", (event) => {
    if (event.defaultPrevented || !event.clipboardData || !embedded()) return;
    const selection = document.getSelection();
    if (!selection || selection.isCollapsed || !selection.rangeCount) return;
    const range = selection.getRangeAt(0).cloneRange();
    const formulas = [...document.querySelectorAll(".katex")].filter((formula) => formula.querySelector(TEX) && selects(range, formula));
    if (!formulas.length) return;

    // The text is still the engine's own reading of the selection, so line
    // breaks and unselectable content come out as in any other copy: each
    // formula is swapped for its TeX, read, and swapped back before the page
    // can paint.
    const { anchorNode, anchorOffset, focusNode, focusOffset } = selection;
    const swapped = formulas.map((formula) => {
      const display = formula.closest(".katex-display");
      const shown = display ?? formula;
      const tex = formula.querySelector(TEX).textContent;
      // A paragraph, so a display formula stands apart as the text around it does.
      const source = document.createElement(display ? "p" : "span");
      source.style.whiteSpace = "pre-wrap";
      source.textContent = display ? `$$\n${tex}\n$$` : `$${tex}$`;
      const startsInside = shown.contains(range.startContainer);
      const endsInside = shown.contains(range.endContainer);
      // Inserted before the old node leaves, so a boundary on either side of the formula still takes it in.
      shown.before(source);
      if (startsInside) range.setStartBefore(source);
      if (endsInside) range.setEndAfter(source);
      shown.remove();
      return [source, shown];
    });
    let text;
    try {
      selection.removeAllRanges();
      selection.addRange(range);
      text = selection.toString();
    } finally {
      for (const [source, shown] of swapped) source.replaceWith(shown);
      selection.setBaseAndExtent(anchorNode, anchorOffset, focusNode, focusOffset);
    }
    // The last paragraph's own line breaks would paste as blank lines after a formula.
    event.clipboardData.setData("text/plain", text.replace(/\n+$/, ""));
    event.preventDefault();
  });
})();
