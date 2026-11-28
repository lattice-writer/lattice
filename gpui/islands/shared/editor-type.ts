/**
 * The editors' type from Settings › Appearance on a visual editor's page:
 * the host sends it with `doc:open` (`editorType`) and again as it changes
 * (`doc:editor-type`), from `editor_type` in
 * `gpui/crates/lattice-gpui/src/structured.rs`. The page sets the root tokens
 * the Tauri app's `use-appearance.ts` sets from the same fields, so the
 * stylesheets the page loads from `src/` draw with them as they do there,
 * and one more the GPUI app alone has: the visual Markdown editor's line
 * width (`--prose-measure`, read by `lattice-visual-editor.css`).
 */
import { editorFontStack, cssFontFamily, PROSE_FONT_SIZE, PROSE_LINE_HEIGHT, SOURCE_LINE_HEIGHT } from "../../../src/settings/editor-fonts";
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
};

/** The measure a line width stands for, or null to keep the editor's own. */
export function proseMeasure(width: string): string | null {
  if (width === "full") return "100%";
  return /^\d{2,3}ch$/.test(width) ? width : null;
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
    "--prose-measure": proseMeasure(type.proseLineWidth),
  };
}

let applied: string | null = null;

/** Set the tokens on the root, and have the editors measure again when they changed. */
export function applyEditorType(type: EditorType | null | undefined, root: HTMLElement = document.documentElement): void {
  if (!type) return;
  const key = JSON.stringify(type);
  if (key === applied) return;
  const first = applied === null;
  applied = key;
  for (const [name, value] of Object.entries(editorTypeTokens(type))) {
    if (value === null) root.style.removeProperty(name);
    else root.style.setProperty(name, value);
  }
  if (first) return;
  // CodeMirror and the visual editor's block window keep the line heights
  // they measured and observe no token; both measure again on a resize
  // (as use-appearance.ts has them do), now and once the faces have loaded.
  const remeasure = () => window.dispatchEvent(new Event("resize"));
  remeasure();
  const faces = [type.sourceFont, type.proseFont].filter(Boolean).map((name) => document.fonts?.load(`16px ${cssFontFamily(name)}`).catch(() => []));
  if (faces.length) void Promise.all(faces).then(remeasure);
}

/** Take the host's editor type on every open and every change. */
export function installEditorType(): void {
  const bridge = host();
  bridge.on("doc:open", (payload) => applyEditorType((payload as { editorType?: EditorType }).editorType));
  bridge.on("doc:editor-type", (payload) => applyEditorType(payload as EditorType));
}
