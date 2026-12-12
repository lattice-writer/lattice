/**
 * The writing surface's caret, drawn. WebKit sizes the native caret from the
 * run it sits in: a line of body text gave a short caret beside inline code
 * and a tall one in an empty paragraph or at a wrapped line's start, and its
 * 1px stroke in text ink was easy to lose. This caret takes its height from
 * the text block it is in (the block's font size, never more than its line),
 * so every line of a paragraph has the same caret and a heading's is scaled
 * to its type, and it is drawn and blinks like the source editor's
 * (`--editor-caret-width`, `--code-caret`, `--editor-caret-blink`). Where the
 * host sends the system caret's phases (the native app's pages), it blinks
 * as the system caret does instead. Either way it jumps to each new place.
 *
 * It shows for an empty text selection in the focused, editable surface,
 * while an input method composes too: handing the caret back to WebKit
 * then showed WebKit's taller one until the composition was committed.
 * Otherwise (a range, a node or gap selection, another field) the native
 * caret and selection paint as usual.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { Extension } from "@tiptap/core";
import { Plugin, PluginKey, TextSelection } from "@tiptap/pm/state";
import type { EditorView } from "@tiptap/pm/view";

/** A caret's height in its block's font size: about a line's ascent and descent. */
export const CARET_EM = 1.2;

/** How long AppKit's caret takes to fade in or out, in four even steps (macOS 27). */
const SYSTEM_FADE_MS = 150;

/**
 * The system caret's blink as keyframes over one cycle of its phases (ms).
 * AppKit opens the on phase with a fade in and the off phase with a fade
 * out; this cycle starts where the caret is solid, so a caret just placed or
 * moved shows at once, as the system's does.
 */
export function systemBlinkKeyframes(on: number, off: number): Keyframe[] {
  const cycle = on + off;
  const fade = Math.min(SYSTEM_FADE_MS, on, off);
  return [
    { offset: 0, opacity: 1 },
    { offset: (on - fade) / cycle, opacity: 1, easing: "steps(4, end)" },
    { offset: on / cycle, opacity: 0 },
    { offset: (cycle - fade) / cycle, opacity: 0, easing: "steps(4, end)" },
    { offset: 1, opacity: 1 },
  ];
}

/** A CSS time in milliseconds, or null for none or one that is not positive. */
function milliseconds(time: string): number | null {
  const match = /^\s*(\d*\.?\d+)(ms|s)\s*$/.exec(time);
  const ms = match ? Number(match[1]) * (match[2] === "s" ? 1000 : 1) : 0;
  return ms > 0 ? ms : null;
}

type Coords = { top: number; bottom: number; left: number };
type Metrics = { fontSize: number; lineHeight: number };

/**
 * Where to draw the caret in its host: at the native caret's x, centered on
 * the line the native caret marks, as tall as the block's type allows.
 * Centering on the line keeps it put as it passes a run in another size
 * (inline code, a superscript), whose box shares the line's middle.
 */
export function caretPlacement(coords: Coords, host: { top: number; left: number }, block: Metrics): { top: number; left: number; height: number } {
  const lineHeight = Number.isFinite(block.lineHeight) && block.lineHeight > 0 ? block.lineHeight : block.fontSize * 1.2;
  const height = Math.min(block.fontSize * CARET_EM, lineHeight);
  const middle = (coords.top + coords.bottom) / 2;
  return { top: middle - height / 2 - host.top, left: coords.left - host.left, height };
}

/** The font metrics of the text block holding `position`. */
function blockMetrics(view: EditorView, position: number): Metrics | null {
  const $at = view.state.doc.resolve(position);
  const { node } = view.domAtPos($at.start());
  const element = node instanceof HTMLElement ? node : node.parentElement;
  if (!element) return null;
  const style = getComputedStyle(element);
  const fontSize = parseFloat(style.fontSize);
  return fontSize > 0 ? { fontSize, lineHeight: parseFloat(style.lineHeight) } : null;
}

class DrawnCaretView {
  private readonly caret: HTMLElement;
  private readonly host: HTMLElement;
  private readonly resize: ResizeObserver | null;
  private frame: number | null = null;
  private placed = "";
  /** The system caret's phases the blink was made for, `on:off` in ms; "" for the stylesheet's blink. */
  private phases = "";
  private blink: Animation | null = null;
  private readonly schedule = () => {
    this.frame ??= requestAnimationFrame(() => {
      this.frame = null;
      this.refresh();
    });
  };

  constructor(private readonly view: EditorView) {
    // The surface's parent: Tiptap's mount, outside ProseMirror's DOM and React's children.
    this.host = view.dom.parentElement ?? view.dom;
    this.host.setAttribute("data-lx-md-caret-host", "");
    this.caret = document.createElement("div");
    this.caret.className = "lx-md-caret";
    this.caret.setAttribute("aria-hidden", "true");
    this.caret.hidden = true;
    this.host.append(this.caret);
    for (const type of ["focus", "blur"]) view.dom.addEventListener(type, this.schedule);
    // A code block or table scrolled sideways moves the text under the caret;
    // the panel's own scroller moves both together.
    view.dom.addEventListener("scroll", this.schedule, true);
    window.addEventListener("focus", this.schedule);
    window.addEventListener("blur", this.schedule);
    // Images loading, blocks drawn into the window above, a panel resized.
    this.resize = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(this.schedule);
    this.resize?.observe(view.dom);
    this.schedule();
  }

  update() {
    this.schedule();
  }

  destroy() {
    if (this.frame != null) cancelAnimationFrame(this.frame);
    for (const type of ["focus", "blur"]) this.view.dom.removeEventListener(type, this.schedule);
    this.view.dom.removeEventListener("scroll", this.schedule, true);
    window.removeEventListener("focus", this.schedule);
    window.removeEventListener("blur", this.schedule);
    this.resize?.disconnect();
    this.blink?.cancel();
    this.view.dom.removeAttribute("data-drawn-caret");
    this.host.removeAttribute("data-lx-md-caret-host");
    this.caret.remove();
  }

  /**
   * The system caret's blink, where the host sends its phases
   * (`--editor-caret-blink-on` and `-off`): a script animation, since where
   * its keyframes fall depends on the phases, which no stylesheet can
   * compute. Read each time the caret shows, which follows a settings change.
   */
  private syncBlink() {
    const style = getComputedStyle(this.caret);
    const on = milliseconds(style.getPropertyValue("--editor-caret-blink-on"));
    const off = milliseconds(style.getPropertyValue("--editor-caret-blink-off"));
    const system = on !== null && off !== null && typeof this.caret.animate === "function" ? { on, off } : null;
    const phases = system ? `${system.on}:${system.off}` : "";
    if (phases === this.phases) return;
    this.phases = phases;
    this.blink?.cancel();
    this.blink = system && this.caret.animate(systemBlinkKeyframes(system.on, system.off), { duration: system.on + system.off, iterations: Infinity });
    // The stylesheet's blink stops while this one runs (lattice-visual-editor.css).
    this.caret.toggleAttribute("data-system-blink", system !== null);
  }

  private hide() {
    this.view.dom.removeAttribute("data-drawn-caret");
    this.caret.hidden = true;
    this.placed = "";
  }

  private refresh() {
    const { view } = this;
    const { selection } = view.state;
    const shown = view.editable && document.hasFocus() && document.activeElement === view.dom
      && selection instanceof TextSelection && selection.empty;
    if (!shown) {
      this.hide();
      return;
    }
    let coords: Coords;
    try {
      coords = view.coordsAtPos(selection.head);
    } catch {
      this.hide();
      return;
    }
    const metrics = blockMetrics(view, selection.head);
    if (!metrics) {
      this.hide();
      return;
    }
    const place = caretPlacement(coords, this.host.getBoundingClientRect(), metrics);
    const key = `${place.left}:${place.top}:${place.height}`;
    // This runs on every keystroke, and each attribute or style write is a DOM
    // mutation (perf:bench's markdown-visual-typing budgets them), so only a
    // change is written: typing along a line moves the caret's x and nothing else.
    if (!view.dom.hasAttribute("data-drawn-caret")) view.dom.setAttribute("data-drawn-caret", "");
    if (key !== this.placed) {
      this.placed = key;
      const height = `${place.height}px`;
      this.caret.style.transform = `translate(${place.left}px, ${place.top}px)`;
      if (this.caret.style.height !== height) this.caret.style.height = height;
    } else if (!this.caret.hidden) return;
    if (this.caret.hidden) {
      this.syncBlink();
      this.caret.hidden = false;
    }
    // A caret that moved shows solid for a full beat before it blinks again,
    // so it stays solid while the writer types. Rewinding the blink restarts
    // it without a style write.
    for (const animation of this.caret.getAnimations?.() ?? []) animation.currentTime = 0;
  }
}

export const DrawnCaret = Extension.create({
  name: "latticeDrawnCaret",
  addProseMirrorPlugins() {
    return [new Plugin({ key: new PluginKey("latticeDrawnCaret"), view: (view) => new DrawnCaretView(view) })];
  },
});
