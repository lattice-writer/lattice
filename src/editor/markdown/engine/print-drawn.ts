/**
 * When a print of a document has drawn everything it will (print-view.tsx):
 * its fonts are loaded, no image, diagram or HTML frame is still on its way,
 * every image has its bytes (HTML blocks' shadow roots included), and nothing
 * in it has changed for a moment, so late layout (a diagram's measured labels,
 * a table's saved widths) has settled too.
 *
 * Polls are counted rather than timed, so the cap holds however busy the page
 * is, and the wait reads no clock.
 */

const POLL_MS = 100;
/** Polls in a row with nothing pending and nothing changed: 300 ms. */
const QUIET_POLLS = 3;
/** Past this the print goes ahead with what has drawn: 20 s. */
const MAX_POLLS = 200;

/** Placeholders the engine's views draw while their content is on its way. */
const WAITING = ".lx-md-image-loading, .lx-md-mermaid-loading, .lx-md-html-frame[data-loading]";

function waiting(root: HTMLElement): boolean {
  if (root.querySelector(WAITING)) return true;
  // An HTML block draws in a shadow root, which no selector from here reaches. Its project image has no source, and
  // counts as complete, until the file is read (html-preview.tsx marks it meanwhile).
  const drawn = Array.from(root.querySelectorAll(".lx-md-html-surface"))
    .flatMap((html) => Array.from(html.shadowRoot?.querySelectorAll("img") ?? []));
  // WebKit marks an image complete once it has its bytes or has failed;
  // the image view marks one it saw load.
  return [...root.querySelectorAll("img"), ...drawn].some((image) =>
    image.hasAttribute("data-loading") || (!image.complete && !image.classList.contains("is-loaded")));
}

/**
 * Call `done(true)` once everything in `root` is drawn and has stayed so for
 * a moment, or `done(false)` when the wait runs out first. Returns a cancel.
 */
export function watchDrawn(root: HTMLElement, done: (drawn: boolean) => void): () => void {
  let fontsReady = !("fonts" in document);
  if (!fontsReady) void document.fonts.ready.then(() => { fontsReady = true; });
  let quiet = 0;
  let polls = 0;
  const observer = new MutationObserver(() => { quiet = 0; });
  observer.observe(root, { subtree: true, childList: true, attributes: true, characterData: true });
  let timer: ReturnType<typeof setTimeout>;
  const finish = (drawn: boolean) => {
    observer.disconnect();
    done(drawn);
  };
  const poll = () => {
    polls += 1;
    quiet = fontsReady && !waiting(root) ? quiet + 1 : 0;
    if (quiet >= QUIET_POLLS) finish(true);
    else if (polls >= MAX_POLLS) finish(false);
    else timer = setTimeout(poll, POLL_MS);
  };
  timer = setTimeout(poll, POLL_MS);
  return () => {
    clearTimeout(timer);
    observer.disconnect();
  };
}
