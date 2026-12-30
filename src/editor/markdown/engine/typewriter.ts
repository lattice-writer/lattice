/**
 * Typewriter mode (Settings › Editor & builds, off unless chosen): the line
 * the caret is on stays in the middle of the pane. When typing wraps onto a
 * new line, or the caret moves by keys or a click, the pane glides there on
 * a critically damped spring (about a quarter of a second, and from rest
 * never past the line), and jumps there at once when the system asks for reduced motion.
 * Room above the first line and below the last lets either reach the
 * middle: the host's `[data-typewriter]` rule in lattice-visual-editor.css,
 * on an editable page only.
 *
 * It waits while a selection is dragged out (and centres where the pointer
 * let go), while an IME composes, and for a scroll the writer makes: a wheel
 * or a press on the pane stops a glide under way.
 *
 * A zoom into a list item (list-zoom.ts) is the one move that stops short of
 * the middle: it opens a new page, so a title too long to fit above the
 * caret's line keeps its first line in view until the writer types or moves.
 *
 * Clean implementation for Lattice.
 */
import { Extension } from "@tiptap/core";
import { Plugin, PluginKey, type EditorState } from "@tiptap/pm/state";
import type { EditorView } from "@tiptap/pm/view";
import { watchPointerHold, type PointerHold } from "../../../lib/pointer-hold";
import { zoomedPos } from "./list-zoom";
import { scrollerOf } from "./viewport-anchor";

/** The spring's natural frequency, per second: settled in about 0.25 s. */
const STIFFNESS = 22;
/** Pixels left above a zoomed title: where it stands without typewriter mode (the surface's --space-16), clear of the breadcrumbs. */
const TITLE_ROOM = 64;

export type Glide = { position: number; velocity: number };

/** One step of a critically damped spring towards `target` over `dt` seconds (exact, so a slow frame never overshoots). */
export function glideStep({ position, velocity }: Glide, target: number, dt: number): Glide {
  const offset = position - target;
  const decay = Math.exp(-STIFFNESS * dt);
  const slope = velocity + STIFFNESS * offset;
  return {
    position: target + (offset + slope * dt) * decay,
    velocity: (velocity - STIFFNESS * slope * dt) * decay,
  };
}

/** Where the pane should scroll so the caret's line sits in its middle, kept within its range. */
export function centredScrollTop(scroller: HTMLElement, caret: { top: number; bottom: number }): number {
  const box = scroller.getBoundingClientRect();
  const wanted = scroller.scrollTop + (caret.top + caret.bottom) / 2 - (box.top + scroller.clientHeight / 2);
  return Math.max(0, Math.min(wanted, scroller.scrollHeight - scroller.clientHeight));
}

const reducedMotion = () => typeof matchMedia === "function" && matchMedia("(prefers-reduced-motion: reduce)").matches;

class TypewriterView {
  private readonly hold: PointerHold;
  private scroller: HTMLElement | null = null;
  private pending: number | null = null;
  private glide: { frame: number; state: Glide; target: number; last: number; written: number } | null = null;
  /** The item the latest change zoomed into, until the pane has been placed for it. */
  private entered: number | null = null;
  private readonly schedule = () => {
    if (!this.enabled()) return;
    this.pending ??= requestAnimationFrame(() => {
      this.pending = null;
      this.centre();
    });
  };
  private readonly stop = () => {
    if (this.glide) cancelAnimationFrame(this.glide.frame);
    this.glide = null;
  };

  constructor(private readonly view: EditorView, private readonly enabled: () => boolean) {
    this.hold = watchPointerHold(view.dom, this.schedule);
    view.dom.addEventListener("compositionend", this.schedule);
  }

  update(view: EditorView, previous: EditorState) {
    if (!this.enabled()) return;
    const { state } = view;
    if (state.doc === previous.doc && state.selection.eq(previous.selection)) return;
    const zoomed = zoomedPos(state);
    const from = zoomedPos(previous);
    // Further in only: on the way out the caret is deeper than the title, and another document is not a zoom.
    this.entered = state.doc === previous.doc && zoomed !== null && (from === null || zoomed > from) ? zoomed : null;
    this.schedule();
  }

  destroy() {
    if (this.pending != null) cancelAnimationFrame(this.pending);
    this.stop();
    this.hold.dispose();
    this.view.dom.removeEventListener("compositionend", this.schedule);
    this.watch(null);
  }

  /** Listen on the pane for the writer's own scrolling, which stops a glide. */
  private watch(scroller: HTMLElement | null) {
    if (scroller === this.scroller) return;
    for (const type of ["wheel", "pointerdown"]) {
      this.scroller?.removeEventListener(type, this.stop);
      scroller?.addEventListener(type, this.stop, { passive: true });
    }
    this.scroller = scroller;
  }

  private centre() {
    const { view } = this;
    if (!this.enabled() || !view.hasFocus() || view.composing || this.hold.held()) return;
    const scroller = scrollerOf(view.dom);
    this.watch(scroller);
    if (!scroller) return;
    let caret: { top: number; bottom: number };
    let title: { top: number } | null;
    try {
      caret = view.coordsAtPos(view.state.selection.head);
      // +2: into the item, then into its title.
      title = this.entered === null ? null : view.coordsAtPos(this.entered + 2);
    } catch {
      return;
    }
    this.entered = null;
    let target = centredScrollTop(scroller, caret);
    if (title) target = Math.min(target, Math.max(0, scroller.scrollTop + title.top - scroller.getBoundingClientRect().top - TITLE_ROOM));
    if (Math.abs(target - scroller.scrollTop) < 1) return;
    if (reducedMotion()) {
      this.stop();
      scroller.scrollTop = target;
      return;
    }
    if (this.glide) {
      this.glide.target = target;
      return;
    }
    const glide = { frame: 0, state: { position: scroller.scrollTop, velocity: 0 }, target, last: performance.now(), written: scroller.scrollTop };
    const step = (now: number) => {
      // Something else scrolled the pane (an outline jump, a search reveal): it wins.
      if (Math.abs(scroller.scrollTop - glide.written) > 1) {
        this.glide = null;
        return;
      }
      glide.state = glideStep(glide.state, glide.target, Math.max(0, Math.min((now - glide.last) / 1000, 0.05)));
      glide.last = now;
      const settled = Math.abs(glide.state.position - glide.target) < 0.5 && Math.abs(glide.state.velocity) < 5;
      scroller.scrollTop = settled ? glide.target : glide.state.position;
      glide.written = scroller.scrollTop;
      if (settled) this.glide = null;
      else glide.frame = requestAnimationFrame(step);
    };
    glide.frame = requestAnimationFrame(step);
    this.glide = glide;
  }
}

/** Off unless the host turns it on: the native app's editor does, from Settings. */
export const Typewriter = Extension.create<{ enabled: () => boolean }>({
  name: "latticeTypewriter",
  addOptions: () => ({ enabled: () => false }),
  addProseMirrorPlugins() {
    const { enabled } = this.options;
    return [new Plugin({ key: new PluginKey("latticeTypewriter"), view: (view) => new TypewriterView(view, enabled) })];
  },
});
