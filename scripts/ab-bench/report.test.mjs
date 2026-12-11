// Intent: a table of numbers measured on a GitHub-hosted runner says they come from a small virtual
// Mac (3 M1 cores), so whoever quotes them can say so. The machine below is what the macos-15 runner
// reported; the expected lines are typed by hand.
import { assert, test } from "vitest";
import { machineLine, summaryOf, tableOf } from "./report.mjs";

const runner = { model: "VirtualMac2,1", chip: "Apple M1 (Virtual)", cores: 3, memoryGiB: 7, virtual: true, runner: { image: "macos15", imageVersion: "20261207.0585.1" } };

test("a hosted runner's results name it as a 3-core M1 virtual machine, slower and noisier than a person's Mac", () => {
  assert.strictEqual(
    machineLine(runner),
    "**Machine**: a GitHub-hosted macOS runner (macos15 20261207.0585.1): Apple M1 (Virtual), 3 cores, 7 GiB, a virtual machine with virtual graphics. Both apps ran on it one at a time, so the comparison is fair, but its times are slower and noisier than a person's Mac would give.",
  );
});

test("a real Mac's results name the Mac without the virtual machine's caveat", () => {
  assert.strictEqual(machineLine({ model: "Mac14,3", chip: "Apple M2", cores: 8, memoryGiB: 16, virtual: false, runner: null }), "**Machine**: a Mac14,3: Apple M2, 8 cores, 16 GiB.");
});

test("the table says which machine it came from before its first row", () => {
  const table = tableOf({ complete: true, mode: "full", machine: runner, summary: summaryOf([]) }).split("\n");
  assert.strictEqual(table[0], machineLine(runner));
  assert.match(table[2], /^\| Metric \|/);
});

// The bug this guards: on the runner the native app's big.pdf page came after more than 30 s in two sessions of
// eight, those sessions gave no settled reading, and the table's n=6 did not say that two slower sessions were left out.
test("a reading some sessions did not give is counted against the kept sessions", () => {
  // The native app's settled readings for big.pdf on one runner, in ms; null where the page did not settle in time.
  const settled = [null, 545, 638, 550, 21135, null, 489, 235];
  const samples = settled.map((ms, round) => ({ round: round + 1, which: "B", measured: { bigPdf: { firstChangeMs: 67, settledMs: ms } } }));
  const table = tableOf({ complete: true, mode: "full", machine: runner, summary: summaryOf(samples) }).split("\n");
  assert.include(table, "| Open a 200-page PDF, Quick Open to settled (ms) | not measured | 548 (235–21135, n=6 of 8) |");
});
