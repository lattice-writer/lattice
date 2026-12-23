// The deck's PDF export in a WebKit view, which is how the Mac app prints.
//
// Upstream's print rules work around Chromium: a `zoom: 2` supersample for its
// blurred layers, and the removal of shadows and gradients, which it writes as
// soft masks that are slow to page through. WebKit needs none of them, and
// under it they change the slide: the zoom spreads lines of text apart, and
// removing gradients takes slide backgrounds with them and hides text filled by
// one. So only Chromium gets them, and WebKit gets workarounds of its own.

import { moduleFilePath, replaceRequired } from "./patch-contract.mjs";

const EXPORT_PDF = "/@open-slide/core/src/app/lib/export-pdf.ts";

/**
 * Ready the gradients under `root` for WebKit's PDF printing. The function's
 * source is pasted into Open Slide's export, so it can use nothing outside it.
 *
 * WebKit writes a gradient into a PDF without its alpha: a fade turns solid and
 * `transparent` prints black. It writes gradient-filled text through a mask that
 * CoreGraphics, and so Preview, honours only over the lower left of the page,
 * 80% of each side (WebKit's 0.8 print scale): outside it the words are cut off
 * or print as a solid bar. And it drops an element's mask: a gradient used as
 * one is painted over the element as solid black.
 *
 * A filtered element is drawn to a bitmap that has neither fault, at the
 * slide's own pixels, and takes everything inside along. So only what would
 * print wrong is filtered, and a translucent background behind content moves to
 * a layer of its own so the content stays as text. A mask applies after its own
 * element's filter, so the filter has to sit on something around it.
 */
export function latticeKeepGradients(root) {
  const translucent = /transparent|rgba\([^)]*,\s*0?(\.\d+)?\)|\/\s*(0?\.\d+|0|\d{1,2}(\.\d+)?%)\s*\)/;
  const bitmap = "opacity(0.999)";
  const pseudoRules = [];
  const outsideTextMask = (element) => {
    const frame = element.closest(".os-print-frame").getBoundingClientRect();
    const range = element.ownerDocument.createRange();
    range.selectNodeContents(element);
    const text = range.getBoundingClientRect();
    return text.top < frame.top + frame.height * 0.2 || text.right > frame.left + frame.width * 0.8;
  };
  for (const [index, element] of [...root.querySelectorAll("*")].entries()) {
    const style = globalThis.getComputedStyle(element);
    for (const pseudo of ["before", "after"]) {
      const drawn = globalThis.getComputedStyle(element, `::${pseudo}`);
      const image = drawn.backgroundImage;
      if (!image?.includes("gradient(") || !translucent.test(image) || drawn.filter !== "none") continue;
      element.setAttribute(`data-lattice-${pseudo}`, String(index));
      pseudoRules.push(`[data-lattice-${pseudo}="${index}"]::${pseudo} { filter: ${bitmap} !important; }`);
    }
    const image = style.backgroundImage;
    // An element that already has a filter is drawn to a bitmap as it is.
    if (!image?.includes("gradient(") || style.filter !== "none") continue;
    const fillsText = (style.backgroundClip || style.webkitBackgroundClip || "").includes("text");
    if (fillsText) {
      if (translucent.test(image) || outsideTextMask(element)) element.style.filter = bitmap;
      continue;
    }
    if (!translucent.test(image)) continue;
    if (element.childNodes.length === 0) {
      element.style.filter = bitmap;
      continue;
    }
    const layer = element.ownerDocument.createElement("div");
    for (const property of ["backgroundImage", "backgroundSize", "backgroundPosition", "backgroundRepeat"]) {
      layer.style[property] = style[property];
    }
    Object.assign(layer.style, {
      position: "absolute",
      inset: "0",
      zIndex: "-1",
      borderRadius: "inherit",
      filter: bitmap,
    });
    if (style.position === "static") element.style.position = "relative";
    element.style.isolation = "isolate";
    element.style.backgroundImage = "none";
    element.appendChild(layer);
  }
  const computed = (element, pseudo) => globalThis.getComputedStyle(element, pseudo);
  const masked = (style) => [style.maskImage, style.webkitMaskImage].some((image) => image && image !== "none");
  const unmoved = (was, element) => {
    const is = element.getBoundingClientRect();
    return ["left", "top", "width", "height"].every((side) => Math.abs(was[side] - is[side]) <= 0.5);
  };
  // Filtering an element makes it what its absolute descendants are placed
  // against. So filter the nearest one where that moves nothing, and at the
  // latest the page's own box.
  const filterAround = (element) => {
    while (!element.classList.contains("os-print-supersample")) {
      const style = computed(element);
      if (!masked(style)) {
        if (style.filter !== "none") return;
        const inside = [...element.querySelectorAll("*")].map((child) => [child.getBoundingClientRect(), child]);
        element.style.filter = bitmap;
        if (inside.every(([was, child]) => unmoved(was, child))) return;
        element.style.filter = "";
      }
      element = element.parentElement;
    }
    if (computed(element).filter === "none") element.style.filter = bitmap;
  };
  // An absolutely placed element can be filtered without the rest of its
  // parent: a copy of it, in a filtered layer over the same box, stands in. A
  // copy, because React still owns the original. It would lose a canvas's
  // pixels and replay a CSS animation, and may not land where the original did.
  const standIn = (element, style) => {
    if (style.position !== "absolute") return false;
    const parts = [element, ...element.querySelectorAll("*")];
    if (parts.some((part) => part.localName === "canvas" || computed(part).animationName !== "none")) return false;
    const layer = element.ownerDocument.createElement("div");
    Object.assign(layer.style, {
      position: "absolute",
      inset: "0",
      zIndex: style.zIndex,
      filter: bitmap,
    });
    const copy = element.cloneNode(true);
    layer.appendChild(copy);
    element.parentElement.insertBefore(layer, element.nextSibling);
    if (!unmoved(element.getBoundingClientRect(), copy)) {
      layer.remove();
      return false;
    }
    element.style.setProperty("display", "none", "important");
    return true;
  };
  // Deepest first, so a copy of an outer element takes its inner fixes along.
  for (const element of [...root.querySelectorAll(".os-print-supersample *")].reverse()) {
    if (["::before", "::after"].some((pseudo) => masked(computed(element, pseudo)))) filterAround(element);
    const style = computed(element);
    if (masked(style) && !standIn(element, style)) filterAround(element.parentElement);
  }
  if (pseudoRules.length === 0) return;
  const sheet = root.ownerDocument.createElement("style");
  sheet.textContent = pseudoRules.join("\n");
  root.appendChild(sheet);
}

export function transformOpenSlidePrintExport(source, id) {
  if (!moduleFilePath(id).endsWith(EXPORT_PDF)) return null;
  const replace = (code, before, after) => replaceRequired(code, before, after, "PDF export");
  // Everything from the supersample rule to the sheet's end is a workaround.
  let transformed = replace(
    source,
    "  /* Supersample:",
    "}\n`;\n\nconst CHROMIUM_PRINT_STYLES = `\n@media print {\n  /* Supersample:",
  );
  // A WKWebView's user agent names neither Safari nor Chrome, so upstream's
  // isSafari() is false there: ask for Chromium instead.
  transformed = replace(
    transformed,
    "  style.textContent = PRINT_STYLES;\n",
    "  const chromium = /Chrome|Chromium|Edg\\//.test(navigator.userAgent);\n"
      + "  style.textContent = chromium ? PRINT_STYLES + CHROMIUM_PRINT_STYLES : PRINT_STYLES;\n",
  );
  transformed = replace(
    transformed,
    "    neutralizeGradientBackgrounds(root);\n",
    "    if (chromium) neutralizeGradientBackgrounds(root);\n    else latticeKeepGradients(root);\n",
  );
  return `${transformed}\n${latticeKeepGradients}\n`;
}
