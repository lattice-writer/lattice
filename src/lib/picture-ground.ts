/**
 * Pictures on the note's ground instead of a white block (picture-ground.css).
 * The light theme multiplies every picture, which needs no reading of it. A
 * dark theme turns over only pictures on white paper, so each is read once and
 * one that is gets `data-paper`.
 */
import "../styles/picture-ground.css";

/** The side of the square a picture is read at: 4096 samples, as the PDF's dark pages take (gpui pdf/dark.rs). */
export const PICTURE_SAMPLES_SIDE = 64;

/**
 * Whether RGBA samples are of a chart, a drawing or a screenshot on white.
 * Either rule will do. The first is the PDF dark pages' `looks_like_paper`:
 * mostly near white with some near black and hardly any colour. The second is
 * for figures with large flat fills (bars, boxes), which the first takes for
 * photographs: white all round the edge, half of it white, a few flat colours.
 */
export function looksLikePaper(rgba: Uint8ClampedArray | Uint8Array): boolean {
  const count = rgba.length / 4;
  let paper = 0;
  let dark = 0;
  let coloured = 0;
  let white = 0;
  let edge = 0;
  let whiteEdge = 0;
  let clear = 0;
  let solid = 0;
  let lightInk = 0;
  const shades = new Map<number, number>();
  for (let index = 0; index < count; index += 1) {
    const at = index * 4;
    const alpha = rgba[at + 3]! / 255;
    // A transparent part is drawn on the paper the light theme gives it.
    const [r, g, b] = [rgba[at]!, rgba[at + 1]!, rgba[at + 2]!].map((channel) => channel * alpha + 255 * (1 - alpha)) as [number, number, number];
    const luma = (54 * r + 183 * g + 19 * b) / 256;
    const low = Math.min(r, g, b);
    const spread = Math.max(r, g, b) - low;
    if (spread > (luma >= 200 ? 64 : 28)) coloured += 1;
    if (luma >= 200) paper += 1;
    if (luma <= 80) dark += 1;
    const x = index % PICTURE_SAMPLES_SIDE;
    const y = Math.floor(index / PICTURE_SAMPLES_SIDE);
    const onEdge = x === 0 || y === 0 || x === PICTURE_SAMPLES_SIDE - 1 || y === PICTURE_SAMPLES_SIDE - 1;
    if (onEdge) edge += 1;
    if (low >= 240) {
      white += 1;
      if (onEdge) whiteEdge += 1;
    }
    const shade = ((r >> 4) << 8) | ((g >> 4) << 4) | (b >> 4);
    shades.set(shade, (shades.get(shade) ?? 0) + 1);
    if (alpha < 0.03) clear += 1;
    else if (alpha >= 0.5) {
      solid += 1;
      if ((54 * rgba[at]! + 183 * rgba[at + 1]! + 19 * rgba[at + 2]!) / 256 >= 200) lightInk += 1;
    }
  }
  // Light strokes on nothing are drawn for a dark ground; turned over they would vanish into it.
  if (clear > count * 0.3 && lightInk >= solid * 0.9) return false;
  if (paper * 100 >= count * 56 && (paper + dark) * 100 >= count * 78 && coloured * 100 <= count * 8) return true;
  const flat = [...shades.values()].sort((a, b) => b - a).slice(0, 8).reduce((sum, samples) => sum + samples, 0);
  return whiteEdge * 100 >= edge * 90 && white * 100 >= count * 50 && flat * 100 >= count * 85 && coloured * 100 <= count * 20;
}

/** Reads a loaded picture and marks `target`, the element a dark theme turns over, if it is on white paper. */
export function markPaper(image: HTMLImageElement, target: Element = image): void {
  const read = () => {
    const canvas = document.createElement("canvas");
    canvas.width = canvas.height = PICTURE_SAMPLES_SIDE;
    // eslint-disable-next-line lingui/no-unlocalized-strings -- a canvas context type
    const context = canvas.getContext("2d", { willReadFrequently: true });
    if (!context) return;
    // Nearest samples: smoothing would average thin lines and text into grey.
    context.imageSmoothingEnabled = false;
    let paper = false;
    try {
      context.drawImage(image, 0, 0, PICTURE_SAMPLES_SIDE, PICTURE_SAMPLES_SIDE);
      paper = looksLikePaper(context.getImageData(0, 0, PICTURE_SAMPLES_SIDE, PICTURE_SAMPLES_SIDE).data);
    } catch (error) {
      // The page may not read a picture from another origin (a network address), so it keeps its colours.
      if (!(error instanceof DOMException && error.name === "SecurityError")) throw error;
    }
    target.toggleAttribute("data-paper", paper);
  };
  // Decoded off the main thread first. A picture WebKit will not decode ahead (a PDF page) is still drawable.
  void (image.decode ? image.decode() : Promise.resolve()).then(read, read);
}

/** As `markPaper`, for a drawing written into the page itself: it is read as the picture it would be on its own. */
export function markPaperDrawing(svg: SVGSVGElement): void {
  const box = svg.getBoundingClientRect();
  const view = svg.viewBox?.baseVal;
  const copy = svg.cloneNode(true) as SVGSVGElement;
  copy.setAttribute("width", String(box.width || view?.width || PICTURE_SAMPLES_SIDE));
  copy.setAttribute("height", String(box.height || view?.height || PICTURE_SAMPLES_SIDE));
  // `currentColor` follows the theme: read as a dark one draws it, so ink that turns light by itself is left alone.
  copy.style.color = "#eee";
  const picture = new Image();
  picture.addEventListener("load", () => markPaper(picture, svg), { once: true });
  // eslint-disable-next-line lingui/no-unlocalized-strings -- a data URL
  picture.src = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(new XMLSerializer().serializeToString(copy))}`;
}
