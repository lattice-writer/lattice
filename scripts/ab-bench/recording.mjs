// Screen recording for scripts/ab-bench.mjs. The recorder writes raw grey
// frames to one file and ffmpeg's showinfo log (one absolute capture time per
// frame) to another. Matroska and MP4 cannot hold epoch-sized timestamps
// (a -copyts recording of them fails to reopen), so the frame times live in
// the log, on the same wall clock as the triggers' Date.now().
import { spawn, spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";

export const FRAME_WIDTH = 320;
export const FRAME_HEIGHT = 200;
const FRAME_BYTES = FRAME_WIDTH * FRAME_HEIGHT;
// The recording and a screenshot go through the same filter, so their frames compare pixel for pixel.
const TO_FRAME = `scale=${FRAME_WIDTH}:${FRAME_HEIGHT},format=gray`;

// On the runner's 1024 x 768 screen, scaled to these frames, the menu bar fills rows 0 to 6 and the Dock rows 184 to 198.
// Launching an app adds its icon to the Dock, shifting the others, and a clock digit or the menu bar's app name is not the app's
// response either, so readings compare only the rows between them, with a margin above the Dock for its bouncing icon.
export const WINDOW_AREA = { from: 8 * FRAME_WIDTH, to: 176 * FRAME_WIDTH };

/** Index of "Capture screen N" in `ffmpeg -f avfoundation -list_devices true -i ""` output; the numbering shifts when a camera is attached. */
export function screenDeviceIndex(listing) {
  const match = listing.match(/\[(\d+)\]\s+Capture screen 0/);
  if (!match) throw new Error("no 'Capture screen 0' device in the avfoundation listing; pass --screen-device");
  return match[1];
}

export function listScreenDevice() {
  const listing = spawnSync("ffmpeg", ["-f", "avfoundation", "-list_devices", "true", "-i", ""], { encoding: "utf8" }).stderr;
  return screenDeviceIndex(listing);
}

/** `-copyts` keeps the capture's wall-clock start offset, which ffmpeg otherwise subtracts, so frame times stay comparable with the triggers' clock. */
export function recorderArgs(inputArgs, rawFile) {
  return ["-y", ...inputArgs, "-copyts", "-vf", `${TO_FRAME},showinfo`, "-f", "rawvideo", "-fps_mode", "passthrough", rawFile];
}

export const screenInput = (device) => ["-f", "avfoundation", "-framerate", "60", "-capture_cursor", "0", "-use_wallclock_as_timestamps", "1", "-i", `${device}:none`];

/** Starts ffmpeg; `stop()` rejects when ffmpeg already exited (a bad device or a missing Screen Recording grant), with its log. */
export function startRecorder(inputArgs, rawFile, logFile, { writeLog }) {
  const child = spawn("ffmpeg", recorderArgs(inputArgs, rawFile), { stdio: ["pipe", "ignore", "pipe"] });
  const chunks = [];
  child.stderr.on("data", (chunk) => chunks.push(chunk));
  let exited = null;
  const done = new Promise((resolve) => child.on("close", (code) => { exited = code; writeLog(Buffer.concat(chunks)); resolve(code); }));
  return {
    exitedEarly: () => exited !== null,
    async stop() {
      if (exited !== null) throw new Error(`ffmpeg exited with ${exited} before it was stopped; see ${logFile}`);
      child.stdin.write("q");
      await done;
    },
  };
}

/** Frames as views into one buffer, with each frame's capture time in seconds. */
export function readRecording(rawFile, logFile, { wallClockNow, toleranceSeconds = 600 } = {}) {
  const raw = readFileSync(rawFile);
  const times = [...readFileSync(logFile, "utf8").matchAll(/pts_time:([0-9.]+)/g)].map((match) => Number(match[1]));
  const frames = [];
  for (let at = 0; at + FRAME_BYTES <= raw.length; at += FRAME_BYTES) frames.push(new Uint8Array(raw.buffer, raw.byteOffset + at, FRAME_BYTES));
  if (frames.length !== times.length) throw new Error(`${frames.length} frames but ${times.length} capture times`);
  if (frames.length === 0) throw new Error("the recording holds no frames");
  if (wallClockNow !== undefined && Math.abs(times[0] - wallClockNow) > toleranceSeconds) {
    throw new Error(`first frame time ${times[0]} is not near the wall clock ${wallClockNow}: the capture clock and the trigger clock differ`);
  }
  return { frames, times };
}

/** A still image, such as a screenshot of the screen the recorder records, as one frame of the recording's size and grey. */
export function stillFrame(file) {
  const result = spawnSync("ffmpeg", ["-loglevel", "error", "-i", file, "-vf", TO_FRAME, "-frames:v", "1", "-f", "rawvideo", "pipe:1"], { maxBuffer: 4 * FRAME_BYTES });
  if (result.status !== 0) throw new Error(`ffmpeg exited ${result.status ?? result.signal} reading ${file}: ${result.stderr}`);
  if (result.stdout.length !== FRAME_BYTES) throw new Error(`${file} gave ${result.stdout.length} bytes, not one ${FRAME_WIDTH} x ${FRAME_HEIGHT} frame`);
  return new Uint8Array(result.stdout);
}

/** Writes one grey frame as a PNG at the recorder's size, so a reading can be checked against the frame it was taken at. */
export function saveFrame(frame, file) {
  const args = ["-loglevel", "error", "-y", "-f", "rawvideo", "-pix_fmt", "gray", "-s", `${FRAME_WIDTH}x${FRAME_HEIGHT}`, "-i", "pipe:0", "-frames:v", "1", file];
  const result = spawnSync("ffmpeg", args, { input: frame });
  if (result.status !== 0) throw new Error(`ffmpeg exited ${result.status ?? result.signal} writing ${file}: ${result.stderr}`);
}
