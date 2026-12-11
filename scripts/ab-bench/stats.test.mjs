// Intent: the A/B benchmark alternates which build runs first, drops a
// warm-up round, keeps at least 7 runs per build summarised by median and
// range, and accepts two repeats only when their medians agree within 10%, or, for idle CPU, within two ticks of ps's CPU clock.
// Expected values below are worked by hand.
import { assert, test } from "vitest";
import { appProcesses, cpuPercent, median, pidSet, psTimeSeconds, IDLE_CPU_FLOOR, repeatsAgree, schedule, summarize, totalRssMb, visualEvents, visualFrames, webkitServicePids } from "./stats.mjs";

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

// Each run's median can sit one tick off, so idle CPU agrees when it differs by at most two 10 ms ticks over 60 s.
test("idle CPU medians one or two ticks apart agree, three ticks apart do not", () => {
  const tick = 1 / 60;
  assert.strictEqual(repeatsAgree(5 * tick, 4 * tick, 0.1, IDLE_CPU_FLOOR), true);
  assert.strictEqual(repeatsAgree(6 * tick, 4 * tick, 0.1, IDLE_CPU_FLOOR), true);
  assert.strictEqual(repeatsAgree(7 * tick, 4 * tick, 0.1, IDLE_CPU_FLOOR), false);
  assert.strictEqual(repeatsAgree(5 * tick, 4 * tick), false);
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

// The bug this guards: on the runner, Return closed the palette, the screen held
// still for over 0.5 s, and only then did the Visual view or the PDF appear; the
// first pause was read as settled, so the reading named the palette closing.
test("settled is the screen the step ends on, not a pause before the result", () => {
  const { frames, times } = recording();
  // The palette closes at frame 35 (grey 120) and the result appears 1 s later, at frame 95 (grey 200).
  for (let i = 0; i < 150; i += 1) {
    if (i >= times.length) times.push(100 + i / 60);
    frames[i] = new Uint8Array(100).fill(i < 35 ? 20 : i < 95 ? 120 : 200);
  }
  const { firstChangeMs, settledMs } = visualEvents(frames, times, 100 + 30 / 60);
  assert.ok(Math.abs(firstChangeMs - (5 / 60) * 1000) < 0.01, `first change ${firstChangeMs}`);
  assert.ok(Math.abs(settledMs - (65 / 60) * 1000) < 0.01, `settled ${settledMs}`);
});

// The bug this guards: launching an app adds its icon to the Dock, which shifts the
// Dock's other icons, and that change was read as the native app's first window.
test("a change outside the compared area is not a change", () => {
  const { frames, times } = recording();
  // Rows 8 and 9 of the 10 x 10 screen are the Dock: it changes at frame 32; the window, in rows 0 to 7, at frame 35.
  for (let i = 32; i < frames.length; i += 1) {
    frames[i] = new Uint8Array(frames[i]);
    frames[i].fill(250, 80, 100);
  }
  const trigger = 100 + 30 / 60;
  const { firstChangeMs } = visualEvents(frames, times, trigger, { area: { from: 0, to: 80 } });
  assert.ok(Math.abs(firstChangeMs - (5 / 60) * 1000) < 0.01, `first change ${firstChangeMs}`);
});

// Full mode keeps the frames named here beside each reading. Found again by the
// reading's time within a millisecond, the classic app's first-change picture was the
// frame before the change: the runner's capture sometimes sends two frames under a millisecond apart.
test("a reading's frames are the frames it compared, even under a millisecond apart", () => {
  const { frames, times } = recording();
  // The window's first frame arrives 0.7 ms after the last dark one.
  times[35] = times[34] + 0.0007;
  assert.deepStrictEqual(visualFrames(frames, times, 100 + 30 / 60), { reference: 29, first: 35, last: 89, settled: 37, screenDiffers: false });
});

// The bug this guards: on the runner, the recordings of four native-app sessions in sixteen showed a placeholder page
// from 0.25 s to the end of big.pdf's window, and settled read the placeholder, while the screenshot taken as the window
// ended showed the page. The same screen captured both ways differed by up to 1%, the placeholder and the page by 17%.
test("settled is not read when the screenshot at the window's end shows a screen the recording did not end on", () => {
  const { frames, times } = recording();
  const trigger = 100 + 30 / 60;
  const sameScreen = new Uint8Array(frames[89]);
  sameScreen[0] = 0;
  const page = new Uint8Array(frames[89]);
  page.fill(40, 0, 17);
  assert.deepStrictEqual(visualFrames(frames, times, trigger, { endFrame: sameScreen }), { reference: 29, first: 35, last: 89, settled: 37, screenDiffers: false });
  assert.deepStrictEqual(visualFrames(frames, times, trigger, { endFrame: page }), { reference: 29, first: 35, last: 89, settled: null, screenDiffers: true });
  const { firstChangeMs, settledMs, endScreenDiffers } = visualEvents(frames, times, trigger, { endFrame: page });
  assert.ok(Math.abs(firstChangeMs - (5 / 60) * 1000) < 0.01, `first change ${firstChangeMs}`);
  assert.strictEqual(settledMs, null);
  assert.strictEqual(endScreenDiffers, true);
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

test("a screen that stops sending frames while still counts as settled once the window has lasted 0.5 s past the last move", () => {
  const { frames, times } = recording();
  // Capture sends frames only on change: nothing arrives after frame 37.
  const cut = 38;
  const trigger = 100 + 30 / 60;
  const settled = visualEvents(frames.slice(0, cut), times.slice(0, cut), trigger, { until: trigger + 1, recordedUntil: trigger + 5 });
  assert.ok(Math.abs(settled.settledMs - (7 / 60) * 1000) < 0.01, `settled ${settled.settledMs}`);
  const tooShort = visualEvents(frames.slice(0, cut), times.slice(0, cut), trigger, { until: trigger + 0.3, recordedUntil: trigger + 5 });
  assert.strictEqual(tooShort.settledMs, null);
  const stopped = visualEvents(frames.slice(0, cut), times.slice(0, cut), trigger, { until: trigger + 1, recordedUntil: trigger + 0.2 });
  assert.strictEqual(stopped.settledMs, null);
});

test("only the app's own processes, its WebKit services and their descendants are the app's", () => {
  const rows = [
    "  10     1  50000 /System/Library/CoreServices/Dock.app/Contents/MacOS/Dock",
    "  20     1  90000 /Users/lab/Lattice B.app/Contents/MacOS/lattice-gpui",
    "  21     1  70000 /System/Library/Frameworks/WebKit.framework/XPCServices/com.apple.WebKit.WebContent.xpc/Contents/MacOS/com.apple.WebKit.WebContent",
    "  22    20  30000 /usr/bin/perl /Library/TeX/texbin/latexmk -pdf main.tex",
    "  23     1  12000 /System/Library/CoreServices/Metadata.framework/Support/mdworker_shared -s mdworker",
    "  24     1  11000 /System/Library/CoreServices/System Events.app/Contents/MacOS/System Events",
    "  25     1  99000 /Users/lab/Lattice B.app/Contents/MacOS/old-helper",
    "  26    20  80000 /Users/lab/Lattice B.app/Contents/Resources/synara-runtime/bin/node /Users/lab/Lattice B.app/Contents/Resources/synara-runtime/server.mjs",
    "  27    20  20000 /Users/lab/Lattice B.app/Contents/MacOS/lattice-gpui-helper plain-argument",
    "  28     1  60000 /System/Library/Frameworks/WebKit.framework/XPCServices/com.apple.WebKit.WebContent.xpc/Contents/MacOS/com.apple.WebKit.WebContent",
    "  29     1  40000 /usr/bin/perl /Library/TeX/texbin/latexmk -pdf other.tex",
    "  30    22  10000 pdflatex -interaction=nonstopmode main.tex",
  ].join("\n");
  const { text, processes } = appProcesses(rows, new Set(["10", "25"]), "/Users/lab/Lattice B.app", new Set(["21"]));
  assert.deepStrictEqual(processes.map((p) => p.pid), ["20", "21", "22", "26", "27", "30"]);
  assert.deepStrictEqual(processes.map((p) => p.command), [
    "Contents/MacOS/lattice-gpui",
    "com.apple.WebKit.WebContent",
    "perl",
    "Contents/Resources/synara-runtime/bin/node",
    "Contents/MacOS/lattice-gpui-helper",
    "pdflatex",
  ]);
  assert.strictEqual(totalRssMb(text), (90000 + 70000 + 30000 + 80000 + 20000 + 10000) / 1024);
});

test("WebKit services are read from launchctl's listing, skipping ones that are not running", () => {
  const listing = [
    "\tservices = {",
    "\t\t       0      - \tcom.apple.WebKit.WebContent",
    "\t\t    4444      - \tcom.apple.WebKit.Networking.17C997FE",
    "\t\t    4443      - \tcom.apple.WebKit.WebContent.7BC2048D",
    "\t\t    4438      - \tcom.apple.SetStoreUpdateService",
    "\t}",
  ].join("\n");
  assert.deepStrictEqual(webkitServicePids(listing), ["4444", "4443"]);
});
