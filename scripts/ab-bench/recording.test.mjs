// Intent: the benchmark's frame times must be on the same wall clock as the
// triggers' Date.now(). A real-time lavfi source stands in for the screen (it needs
// no Screen Recording grant) and goes through the recorder's own arguments.
import { spawnSync } from "node:child_process";
import { mkdtempSync, rmSync, statSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { assert, test } from "vitest";
import { FRAME_HEIGHT, FRAME_WIDTH, readRecording, recorderArgs, screenDeviceIndex } from "./recording.mjs";

const hasFfmpeg = spawnSync("ffmpeg", ["-version"]).status === 0;

test("the screen is found by name, not by a fixed index", () => {
  assert.strictEqual(screenDeviceIndex("[AVFoundation indev @ 0x1] [0] Capture screen 0"), "0");
  assert.strictEqual(screenDeviceIndex("[1] FaceTime HD Camera\n[2] Capture screen 0\n[3] Capture screen 1"), "2");
  assert.throws(() => screenDeviceIndex("[0] FaceTime HD Camera"), /Capture screen 0/);
});

test("a log with a different number of frame times than frames is refused", () => {
  const dir = mkdtempSync(path.join(os.tmpdir(), "ab-bench-test-"));
  try {
    writeFileSync(path.join(dir, "r.gray"), new Uint8Array(FRAME_WIDTH * FRAME_HEIGHT * 2));
    writeFileSync(path.join(dir, "r.log"), "pts_time:10.000000\n");
    assert.throws(() => readRecording(path.join(dir, "r.gray"), path.join(dir, "r.log")), /2 frames but 1 capture times/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test.skipIf(!hasFfmpeg)("frame times from the recorder's arguments are wall-clock times and match the frames", () => {
  const dir = mkdtempSync(path.join(os.tmpdir(), "ab-bench-test-"));
  try {
    const [raw, log] = [path.join(dir, "r.gray"), path.join(dir, "r.log")];
    const startedAt = Date.now() / 1000;
    const input = ["-t", "1", "-f", "lavfi", "-use_wallclock_as_timestamps", "1", "-i", "testsrc=size=640x400:rate=60,realtime"];
    const run = spawnSync("ffmpeg", recorderArgs(input, raw), { encoding: "utf8" });
    writeFileSync(log, run.stderr);
    assert.strictEqual(run.status, 0, run.stderr);
    assert.strictEqual(statSync(raw).size % (FRAME_WIDTH * FRAME_HEIGHT), 0);
    const { frames, times } = readRecording(raw, log, { wallClockNow: startedAt, toleranceSeconds: 30 });
    assert.ok(frames.length > 10, `${frames.length} frames`);
    assert.ok(Math.abs(times[0] - startedAt) < 30, `first frame ${times[0]} vs start ${startedAt}`);
    assert.ok(times.every((time, i) => i === 0 || time >= times[i - 1]), "frame times go backwards");
    assert.throws(() => readRecording(raw, log, { wallClockNow: startedAt - 86400 }), /not near the wall clock/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
