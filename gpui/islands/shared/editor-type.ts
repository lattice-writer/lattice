/**
 * The editors' type from Settings › Appearance on a visual editor's page:
 * the host sends it with `doc:open` (`editorType`) and again as it changes
 * (`doc:editor-type`), from `editor_type` in
 * `gpui/crates/lattice-gpui/src/structured/editor_type.rs`. The page sets the
 * root tokens the Tauri app's `use-appearance.ts` sets from the same fields, so
 * the stylesheets the page loads from `src/` draw with them as they do there,
 * and one more the GPUI app alone has: the visual editors' line width
 * (`--prose-measure`, read by `lattice-visual-editor.css`, the paper header
 * and LaTeX Visual's `latex-visual.css`). A width in characters is set in pixels of the prose face: a `ch`
 * token would resolve in the font of each element that reads it, and the
 * header and the eligibility notice beside the text are in the interface face.
 * The host also sends the system caret's blink (`caretBlink`, macOS only),
 * which the page's carets keep (`--editor-caret-blink` and its phases).
 */
import { editorFontStack, cssFontFamily, PROSE_FONT_SIZE, PROSE_LINE_HEIGHT, SOURCE_LINE_HEIGHT } from "../../../src/settings/editor-fonts";
import { useSyncExternalStore } from "react";
import { host } from "./host";

export type EditorType = {
  editorFontSize: number;
  sourceFont: string;
  sourceLineHeight: number;
  proseFont: string;
  proseFontSize: number;
  proseLineHeight: number;
  /** `default`, `<n>ch` or `full` (lattice-settings' `ProseLineWidth`). */
  proseLineWidth: string;
  /** Settings › Editor & builds › Smart punctuation, for the visual Markdown editor. */
  smartTypography?: boolean;
  /** Settings › Editor & builds › Typewriter mode, for the visual Markdown editor. */
  typewriter?: boolean;
  /**
   * Settings › Editor & builds › Check spelling: WebKit's misspelling marks
   * on the page (its root's `spellcheck`). The LaTeX page's CodeMirror
   * turns them off for itself, Harper drawing its own.
   */
  spellcheck?: boolean;
  /** Settings › Editor & builds › Show LaTeX completions while typing, for the LaTeX page. */
  latexCompleteOnTyping?: boolean;
  /**
   * How long the system's caret shows and hides, in milliseconds (macOS's
   * `NSTextInsertionPointBlinkPeriodOn` and `…Off`, else AppKit's own), each
   * phase opening with AppKit's 150 ms fade.
   */
  caretBlink?: { on: number; off: number };
};

/** The measure a line width stands for, or null to keep the editor's own. */
export function proseMeasure(width: string): string | null {
  if (width === "full") return "100%";
  return /^\d{2,3}ch$/.test(width) ? width : null;
}

/**
 * The root tokens for the system caret's blink, null to keep theme.css's:
 * each phase, which the visual editor's drawn caret blinks to
 * (drawn-caret.ts), and the cycle they make, which CodeMirror's caret blinks
 * over, half on and half off.
 */
export function caretBlinkTokens(blink: EditorType["caretBlink"]): Record<string, string | null> {
  const phase = (ms: number | undefined) => (ms !== undefined && Number.isFinite(ms) && ms > 0 ? ms : null);
  const on = phase(blink?.on);
  const off = phase(blink?.off);
  if (on === null || off === null) return { "--editor-caret-blink": null, "--editor-caret-blink-on": null, "--editor-caret-blink-off": null };
  return { "--editor-caret-blink": `${on + off}ms`, "--editor-caret-blink-on": `${on}ms`, "--editor-caret-blink-off": `${off}ms` };
}

/**
 * Each root token and its value, null to remove it: a default leaves its
 * token to theme.css, as in the Tauri app.
 */
export function editorTypeTokens(type: EditorType): Record<string, string | null> {
  return {
    "--editor-font-size": `${type.editorFontSize}px`,
    "--source-font": type.sourceFont ? editorFontStack(type.sourceFont, "--editor-font") : null,
    "--source-line-height": type.sourceLineHeight !== SOURCE_LINE_HEIGHT ? String(type.sourceLineHeight) : null,
    "--prose-font": type.proseFont ? editorFontStack(type.proseFont, "--reading-font") : null,
    "--prose-font-size": type.proseFontSize !== PROSE_FONT_SIZE ? `${type.proseFontSize}px` : null,
    "--prose-line-height": type.proseLineHeight !== PROSE_LINE_HEIGHT ? String(type.proseLineHeight) : null,
    "--prose-reading-line-height": type.proseLineHeight !== PROSE_LINE_HEIGHT ? String(type.proseLineHeight) : null,
    "--prose-wide-line-height": type.proseLineHeight !== PROSE_LINE_HEIGHT ? String(type.proseLineHeight) : null,
    "--prose-measure": proseMeasure(type.proseLineWidth),
    ...caretBlinkTokens(type.caretBlink),
  };
}

/** A measure in `ch` as pixels of the prose face at its size, from a probe on the page. */
function inProsePixels(measure: string): string {
  if (!measure.endsWith("ch")) return measure;
  const probe = document.createElement("span");
  probe.style.cssText = `position:absolute;visibility:hidden;font-family:var(--prose-font);font-size:var(--prose-font-size);width:${measure}`;
  document.body.appendChild(probe);
  const width = probe.getBoundingClientRect().width;
  probe.remove();
  return width > 0 ? `${Math.round(width * 100) / 100}px` : measure;
}

let applied: string | null = null;
let current: EditorType | null = null;
const listeners = new Set<() => void>();
const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => listeners.delete(listener);
};

/** The editor type the host last sent, for a page's React tree. */
export function useEditorType(): EditorType | null {
  return useSyncExternalStore(subscribe, () => current);
}

/** Set the tokens on the root, and have the editors measure again when they changed. */
export function applyEditorType(type: EditorType | null | undefined, root: HTMLElement = document.documentElement): void {
  if (!type) return;
  root.spellcheck = type.spellcheck !== false;
  if (JSON.stringify(type) !== JSON.stringify(current)) {
    current = type;
    for (const listener of listeners) listener();
  }
  // Only a change to the tokens makes the editors measure again.
  const tokens = editorTypeTokens(type);
  const key = JSON.stringify(tokens);
  if (key === applied) return;
  const first = applied === null;
  applied = key;
  for (const [name, value] of Object.entries(tokens)) {
    if (value === null) root.style.removeProperty(name);
    else root.style.setProperty(name, value);
  }
  const measure = tokens["--prose-measure"];
  const setMeasure = () => {
    if (measure && applied === key) root.style.setProperty("--prose-measure", inProsePixels(measure));
  };
  setMeasure();
  // The prose face may still be loading: measure again once it has.
  void document.fonts?.ready.then(setMeasure);
  if (first) return;
  // CodeMirror and the visual editor's block window keep the line heights
  // they measured and observe no token; both measure again on a resize
  // (as use-appearance.ts has them do), now and once the faces have loaded.
  const remeasure = () => window.dispatchEvent(new Event("resize"));
  remeasure();
  const faces = [type.sourceFont, type.proseFont].filter(Boolean).map((name) => document.fonts?.load(`16px ${cssFontFamily(name)}`).catch(() => []));
  if (faces.length) void Promise.all(faces).then(() => { setMeasure(); remeasure(); });
}

/** Take the host's editor type on every open and every change. */
export function installEditorType(): void {
  const bridge = host();
  bridge.on("doc:open", (payload) => applyEditorType((payload as { editorType?: EditorType }).editorType));
  bridge.on("doc:editor-type", (payload) => applyEditorType(payload as EditorType));
}
