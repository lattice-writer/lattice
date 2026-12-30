/**
 * The passage a part of a formula makes, for what reads the page from outside
 * the editor (a paper's Add to note): the browser's own selection covers the
 * whole formula. Kept apart so that reader does not load the editor.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
export type SelectedPassage = { text: string; end?: DOMRect };

const readers = new WeakMap<Element, () => SelectedPassage | null>();

export function registerPassage(surface: Element, read: () => SelectedPassage | null) {
  readers.set(surface, read);
}

/** The editor's passage under `root`, or null where the browser's selection already says what is selected. */
export function formulaPassageWithin(root: Element): SelectedPassage | null {
  const surface = root.querySelector(".ProseMirror");
  const selection = surface?.ownerDocument.getSelection();
  // The editor keeps its selection while the page's moves elsewhere, to a paper's title, say.
  if (!surface || !selection?.rangeCount || !surface.contains(selection.getRangeAt(0).commonAncestorContainer)) return null;
  return readers.get(surface)?.() ?? null;
}

/** What the page has selected under `root`, as text: a part of a formula as that part. */
export function selectedTextWithin(root: Element): string {
  const selection = window.getSelection();
  const anchor = selection?.anchorNode;
  return anchor && root.contains(anchor) ? formulaPassageWithin(root)?.text ?? selection.toString() : "";
}
