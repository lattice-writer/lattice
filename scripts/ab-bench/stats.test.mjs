// Intent: the captain's perf-ab brief asks for alternating A/B runs, a
// discarded warm-up, at least 7 kept runs summarised by median and range, and
// two repeats agreeing within 10%. Expected values below are worked by hand.
import { assert, test } from "vitest";
import { cpuPercent, median, psTimeSeconds, repeatsAgree, schedule, summarize, totalRssMb, visualEvents } from "./stats.mjs";

test("schedule alternates which app goes first and marks only round 0 as warm-up", () => {
  const rounds = schedule(7);
  assert.strictEqual(rounds.length, 8);
  assert.deepStrictEqual(rounds.map((r) => r.order.join("")), ["AB", "BA", "AB", "BA", "AB", "BA", "AB", "BA"]);
  assert.deepStrictEqual(rounds.map((r) => r.warmup), [true, false, false, false, false, false, false, false]);
});

test("schedule refuses fewer than 7 kept runs", () => {
  assert.throws(() => schedule(6), /at least 7/);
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

test("a recording that never changes has no first change", () => {
  const frames = Array.from({ length: 30 }, () => new Uint8Array(100).fill(5));
  const times = frames.map((_, i) => i / 60);
  assert.deepStrictEqual(visualEvents(frames, times, 0.1), { firstChangeMs: null, settledMs: null });
});

test("memory sums every row of the lab user's processes, in MB", () => {
  assert.strictEqual(totalRssMb("  101  102400\n  202  204800\n  303  102400\n"), 400);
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
});
