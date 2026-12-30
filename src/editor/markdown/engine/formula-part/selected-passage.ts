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

/** The editor's passage under `root`, or null where the browser's selection already says it. */
export function formulaPassageWithin(root: Element): SelectedPassage | null {
  const surface = root.querySelector(".ProseMirror");
  return (surface && readers.get(surface)?.()) ?? null;
}
