/**
 * PDF files that reach Add papers from outside its box: a drop from Finder
 * or Explorer on the Papers panel or the sheet. The sheet takes them when it
 * is open; otherwise the app opens it with them as its first lines.
 */
type Take = (paths: string[]) => void;

let taker: Take | null = null;
let opener: Take | null = null;

/** The open Add papers sheet's way of taking files; returns how to stop. */
export function takePdfPaths(take: Take): () => void {
  taker = take;
  return () => { if (taker === take) taker = null; };
}

/** The app's way of opening the sheet with files, for when none is open. */
export function openWithPdfPaths(open: Take): () => void {
  opener = open;
  return () => { if (opener === open) opener = null; };
}

export const isPdfFile = (path: string) => /\.pdf$/i.test(path);

/** Hands dropped files to the open sheet, or opens one with them. */
export function offerPdfPaths(paths: string[]) {
  (taker ?? opener)?.(paths);
}
