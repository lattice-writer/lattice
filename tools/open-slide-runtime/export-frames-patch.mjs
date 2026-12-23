// A deck's export finishes while its window is out of sight.
//
// Open Slide's exporters wait on animation frames (html-to-image waits for one
// after every picture it decodes), and WebKit runs none in a page it reports
// hidden: in the Mac app with Lattice hidden, an export stood at the page it had
// reached until the writer came back. So while an export runs, a frame a hidden
// page is owed runs as a task instead. A task, not a timer: WebKit slows a
// hidden page's timers to one a second.

import { moduleFilePath, replaceRequired } from "./patch-contract.mjs";

const SLIDE_ROUTE = "/@open-slide/core/src/app/routes/slide.tsx";

/** Exported for its test, which runs it against stand-ins for the page. */
export const KEEP_FRAMES = `
// A view can report itself visible and still run no frames.
const LATTICE_STALLED_FRAME_MS = 1000;
let latticeExports = 0;
let latticeStopKeepingFrames = () => {};

async function latticeKeepFrames<T>(run: () => Promise<T>): Promise<T> {
  if (latticeExports++ === 0) {
    const request = window.requestAnimationFrame;
    const cancel = window.cancelAnimationFrame;
    // By frame id, how each frame still owed is run or dropped.
    const owed = new Map<number, { standIn: () => void; drop: () => void }>();
    const onHidden = () => {
      if (document.visibilityState === 'hidden') for (const frame of [...owed.values()]) frame.standIn();
    };
    document.addEventListener('visibilitychange', onHidden);
    window.requestAnimationFrame = (callback) => {
      const channel = new MessageChannel();
      let timer: ReturnType<typeof setTimeout> | undefined;
      const drop = () => {
        owed.delete(id);
        cancel.call(window, id);
        clearTimeout(timer);
        channel.port1.close();
      };
      const deliver = (time: number) => {
        drop();
        callback(time);
      };
      const id: number = request.call(window, deliver);
      const standIn = () => {
        channel.port1.onmessage = () => deliver(performance.now());
        channel.port2.postMessage(null);
      };
      owed.set(id, { standIn, drop });
      if (document.visibilityState === 'hidden') standIn();
      else timer = setTimeout(() => deliver(performance.now()), LATTICE_STALLED_FRAME_MS);
      return id;
    };
    window.cancelAnimationFrame = (id) => {
      const frame = owed.get(id);
      if (frame) frame.drop();
      else cancel.call(window, id);
    };
    latticeStopKeepingFrames = () => {
      document.removeEventListener('visibilitychange', onHidden);
      // Frames asked for meanwhile by the rest of the page stay owed to it.
      window.requestAnimationFrame = request;
      window.cancelAnimationFrame = cancel;
    };
  }
  try {
    return await run();
  } finally {
    if (--latticeExports === 0) latticeStopKeepingFrames();
  }
}
`;

export function transformOpenSlideExportFrames(source, id) {
  if (!moduleFilePath(id).endsWith(SLIDE_ROUTE)) return null;
  const html = replaceRequired(
    source,
    "await exportSlideAsHtml(slide, slideId);",
    "await latticeKeepFrames(() => exportSlideAsHtml(slide, slideId));",
    "slide HTML export",
  );
  const progress = replaceRequired(
    html,
    "await opts.run(show);",
    "await latticeKeepFrames(() => opts.run(show));",
    "slide progress export",
  );
  return progress + KEEP_FRAMES;
}
