// Intent: the A/B benchmark alternates which build runs first, drops a
// warm-up round, keeps at least 7 runs per build summarised by median and
// range, and accepts two repeats only when their medians agree within 10%.
// Expected values below are worked by hand.
import { assert, test } from "vitest";
import { cpuPercent, median, pidSet, psTimeSeconds, repeatsAgree, schedule, summarize, totalRssMb, visualEvents } from "./stats.mjs";

test("schedule alternates which app goes first and marks only round 0 as warm-up", () => {
  const rounds = schedule(8);
  assert.strictEqual(rounds.length, 9);
  assert.deepStrictEqual(rounds.map((r) => r.order.join("")), ["AB", "BA", "AB", "BA", "AB", "BA", "AB", "BA", "AB"]);
  assert.deepStrictEqual(rounds.filter((r) => !r.warmup).map((r) => r.order[0]).sort().join(""), "AAAABBBB");
  assert.deepStrictEqual(rounds.map((r) => r.warmup), [true, false, false, false, false, false, false, false, false]);
});

test("schedule refuses fewer than 7 kept runs and an odd count, which would favour one app going first", () => {
  assert.throws(() => schedule(6), /at least 7/);
  assert.throws(() => schedule(7), /even number/);
});

test("median and range of an odd and an even sample", () => {
  assert.strictEqual(median([9, 1, 5]), 5);
  assert.strictEqual(median([4, 1, 3, 10]), 3.5);
  assert.deepStrictEqual(summarize([310, 290, 305, 295, 300, 330, 280]), { n: 7, median: 300, min: 280, max: 330 });
});

test("repeat check passes at 9.9% and fails at 12%", () => {
  assert.strictEqual(repeatsAgree(1000, 901), true);
  assert.strictEqual(repeatsAgree(1000, 880), false);
});

// A 10x10 grey screen: dark until the trigger, a window appears 5 frames
// after it (60 fps), keeps loading for 3 frames, then stays still.
function recording() {
  const frames = [];
  const times = [];
  const screen = (fill) => new Uint8Array(100).fill(fill);
  for (let i = 0; i < 90; i += 1) {
    times.push(100 + i / 60);
    if (i < 35) frames.push(screen(20));
    else if (i < 38) frames.push(screen(20 + (i - 34) * 60));
    else frames.push(screen(200));
  }
  return { frames, times };
}

test("visual events are measured from the trigger in milliseconds at 60 fps", () => {
  const { frames, times } = recording();
  const trigger = 100 + 30 / 60;
  const { firstChangeMs, settledMs } = visualEvents(frames, times, trigger);
  assert.ok(Math.abs(firstChangeMs - (5 / 60) * 1000) < 0.01, `first change ${firstChangeMs}`);
  assert.ok(Math.abs(settledMs - (7 / 60) * 1000) < 0.01, `settled ${settledMs}`);
});

test("a pause shorter than the still period does not settle the screen", () => {
  const { frames, times } = recording();
  // The window paints again 10 frames (0.17 s) after the first burst ended, before 0.5 s of stillness.
  const second = new Uint8Array(100).fill(90);
  for (let i = 47; i < frames.length; i += 1) frames[i] = second;
  const { settledMs } = visualEvents(frames, times, 100 + 30 / 60);
  assert.ok(Math.abs(settledMs - (17 / 60) * 1000) < 0.01, `settled ${settledMs}`);
});

test("pidSet reads the pids of ps rows and ignores anything else", () => {
  assert.deepStrictEqual(pidSet("101\n  303 \nPID\n\n"), new Set(["101", "303"]));
});

test("a change after the step's window is not read as the step's", () => {
  const { frames, times } = recording();
  const trigger = 100;
  assert.deepStrictEqual(visualEvents(frames, times, trigger, { until: 100 + 30 / 60 }), { firstChangeMs: null, settledMs: null });
});

test("a recording that never changes has no first change", () => {
  const frames = Array.from({ length: 30 }, () => new Uint8Array(100).fill(5));
  const times = frames.map((_, i) => i / 60);
  assert.deepStrictEqual(visualEvents(frames, times, 0.1), { firstChangeMs: null, settledMs: null });
});

test("memory sums the processes started after the snapshot, in MiB", () => {
  const rows = "  101  102400\n  202  204800\n  303  102400\n";
  assert.strictEqual(totalRssMb(rows), 400);
  assert.strictEqual(totalRssMb(rows, pidSet("101\n303\n")), 200);
});

test("ps time parses minutes, hours and days", () => {
  assert.strictEqual(psTimeSeconds("1:02.50"), 62.5);
  assert.strictEqual(psTimeSeconds("1:01:01.00"), 3661);
  assert.strictEqual(psTimeSeconds("2-00:00:01"), 172801);
});

test("idle CPU counts only processes present at both samples", () => {
  const before = "10 0:10.00\n20 0:05.00\n";
  const after = "10 0:10.60\n20 0:05.00\n30 9:00.00\n";
  assert.strictEqual(Math.round(cpuPercent(before, after, 60)), 1);
  assert.strictEqual(cpuPercent(before, after, 60, new Set(["10"])), 0);
});
