/**
 * When a page has drawn the document it was given, so the host may show it
 * (`doc:drawn`; the host keeps the page hidden until then).
 *
 * WebKit runs no animation frames for a hidden page, so frames cannot say
 * so. The page waits instead for: one task after the editor's commit, so the
 * work its effects queued (a long document's deferred load, a re-render)
 * has run; a layout, which starts loading the fonts the text is set in;
 * those fonts; and a last layout in them. Shown then, the page's next frame
 * paints a laid-out document in its own fonts. A font that never settles is
 * waited for at most `FONTS_WAIT_MS`.
 */

/** The longest the page waits for its fonts before it says it has drawn. */
export const FONTS_WAIT_MS = 1000;

/** Call `post` once the page has drawn; the returned function cancels it. */
export function whenDrawn(post: () => void): () => void {
  let settled = false;
  let fontsWait: ReturnType<typeof setTimeout> | undefined;
  const channel = new MessageChannel();
  const finish = () => {
    if (settled) return;
    settled = true;
    clearTimeout(fontsWait);
    layOut();
    post();
  };
  channel.port1.onmessage = () => {
    channel.port1.close();
    if (settled) return;
    layOut();
    fontsWait = setTimeout(finish, FONTS_WAIT_MS);
    // Read after the layout: the set's `ready` is replaced once a load starts.
    void document.fonts.ready.then(finish, finish);
  };
  // A message, not a timer: React schedules its renders as messages too, so
  // one already queued runs before this one.
  channel.port2.postMessage(null);
  return () => {
    settled = true;
    clearTimeout(fontsWait);
    channel.port1.close();
  };
}

/** Reading a box's size lays the whole document out. */
function layOut() {
  void document.documentElement.offsetHeight;
}
