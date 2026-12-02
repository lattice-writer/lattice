// Which of the projection's presenter-bar buttons the writer hid, and the one
// file that answers it for the whole app.
//
// The preference is per app rather than per deck: a writer who hides fullscreen
// because the deck never leaves fullscreen wants it gone in the next deck too.
// It cannot live in the webview's storage, because the runtime listens on an
// ephemeral loopback port and every presentation is therefore a different
// origin. So it lives in a file under the state root the host passes, the same
// for every deck and every launch of this build.
//
// Only hidden ids are stored. A button the file does not name is visible, so a
// runtime update that adds a button shows it instead of silently hiding it, and
// an id from an older or newer build that the bar no longer draws is ignored.

import { promises as fs } from "node:fs";
import path from "node:path";

/**
 * Every button the presentation bar can draw, in bar order. The counter and
 * the elapsed clock are not buttons and are never hidden.
 */
export const PRESENT_BAR_BUTTONS = [
  "prev",
  "next",
  "overview",
  "blackout",
  "whiteout",
  "laser",
  "presenter",
  "fullscreen",
  "help",
  "exit",
];

/**
 * The stored preference as a list of buttons this bar still has. Anything else
 * in it — a non-array, unknown ids, duplicates — is dropped, so a hand-edited
 * or stale file can only ever hide a button that exists.
 */
export function presentBarHidden(stored) {
  const ids = Array.isArray(stored) ? stored : [];
  return PRESENT_BAR_BUTTONS.filter((id) => ids.includes(id));
}

export function isPresentBarButtonVisible(stored, id) {
  return !presentBarHidden(stored).includes(id);
}

function presentBarFile(stateRoot) {
  return path.join(stateRoot, "present-bar.json");
}

/** The stored preference; every button visible when the file is missing or unreadable. */
export async function readPresentBarHidden(stateRoot) {
  let contents;
  try {
    contents = await fs.readFile(presentBarFile(stateRoot), "utf8");
  } catch {
    return [];
  }
  try {
    return presentBarHidden(JSON.parse(contents).hidden);
  } catch {
    return [];
  }
}

/**
 * Replace the stored preference, atomically: the projection window and the
 * presenter window both write it, and a torn file would silently reset the
 * writer's bar. A write that fails leaves the previous file intact.
 */
export async function writePresentBarHidden(stateRoot, hidden) {
  const normalized = presentBarHidden(hidden);
  await fs.mkdir(stateRoot, { recursive: true });
  const file = presentBarFile(stateRoot);
  const partial = `${file}.${process.pid}.${Math.random().toString(16).slice(2)}.tmp`;
  try {
    await fs.writeFile(partial, `${JSON.stringify({ hidden: normalized })}\n`);
    await fs.rename(partial, file);
  } catch (error) {
    await fs.rm(partial, { force: true });
    throw error;
  }
  return normalized;
}

/**
 * The runtime's route for the preference, or false when the path is another
 * one. The caller has already checked the request came from this session's
 * own page, so the only work here is the file and the size of a write.
 */
export async function handlePresentBarRequest(req, res, pathname, stateRoot) {
  if (pathname !== "/__lattice/present-bar") return false;
  const send = (status, body) => {
    res
      .writeHead(status, { "cache-control": "no-store", "content-type": "application/json" })
      .end(JSON.stringify(body));
  };
  if (req.method === "GET") {
    send(200, { hidden: await readPresentBarHidden(stateRoot) });
    return true;
  }
  if (req.method !== "POST") {
    send(405, { error: "GET or POST" });
    return true;
  }
  try {
    const chunks = [];
    let size = 0;
    for await (const chunk of req) {
      size += chunk.length;
      if (size > 4 * 1024) throw new Error("Present bar preference is too large");
      chunks.push(chunk);
    }
    const body = JSON.parse(Buffer.concat(chunks).toString("utf8") || "{}");
    send(200, { hidden: await writePresentBarHidden(stateRoot, body.hidden) });
  } catch (error) {
    send(400, { error: error.message });
  }
  return true;
}
