// @vitest-environment node
import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { MAX_PASSES, PASS_STEP, decide, greenE2e, nightStart, summary } from "./nightly-due.mjs";

// The night these tests run in begins at 18:00 UTC on 2026-11-29.
const now = new Date("2026-11-30T12:00:00Z");
const at = (hours) => new Date(Date.parse("2026-11-29T18:00:00Z") + hours * 3_600_000).toISOString();
const run = (id, hours, event = "schedule", sha = "0123456789abcdef") => ({ id, created_at: at(hours), event, head_sha: sha });
const e2e = (conclusion) => ({ name: "e2e", conclusion });
const jobOf = (byRun) => async (id) => byRun[id] ?? [];
// An e2e job as the jobs API lists it, with the marker step run or skipped.
const pass = (conclusion, marker = "success") => ({ ...e2e(conclusion), steps: [{ name: PASS_STEP, conclusion: marker }] });

describe("nightly-due: the night", () => {
  it("begins at 18:00 UTC of the day a run happens in, or the day before before that hour", () => {
    expect(nightStart(new Date("2026-11-30T18:00:00Z"))).toBe(Date.parse("2026-11-30T18:00:00Z"));
    expect(nightStart(new Date("2026-11-30T23:59:59Z"))).toBe(Date.parse("2026-11-30T18:00:00Z"));
    expect(nightStart(new Date("2026-11-30T02:42:24Z"))).toBe(Date.parse("2026-11-29T18:00:00Z"));
    expect(nightStart(new Date("2026-11-30T17:59:59Z"))).toBe(Date.parse("2026-11-29T18:00:00Z"));
  });
});

describe("nightly-due: what proves a night", () => {
  it("is a run whose e2e job ran to success, and nothing else", () => {
    expect(greenE2e([e2e("success"), { name: "due", conclusion: "success" }])).toEqual(e2e("success"));
    expect(greenE2e([e2e("skipped")])).toBeNull();
    expect(greenE2e([e2e("failure")])).toBeNull();
    expect(greenE2e([e2e("cancelled")])).toBeNull();
    expect(greenE2e([{ name: "due", conclusion: "success" }])).toBeNull();
  });
});

describe("nightly-due: the decision", () => {
  it("runs a night with no run yet, and one whose runs only skipped or failed", async () => {
    expect(await decide({ self: 9, runs: [], jobsOf: jobOf({}), now })).toMatchObject({ run: true });
    const runs = [run(8, 0.5), run(7, 6)];
    const byRun = { 7: [e2e("failure")], 8: [e2e("skipped", "e2e — skipped: …")] };
    const decision = await decide({ self: 9, runs, jobsOf: jobOf(byRun), now });
    expect(decision).toMatchObject({ run: true, why: "no green e2e since 2026-11-29 18:00 UTC in its 2 runs" });
    expect(decision.attempts).toEqual([
      { id: 8, event: "schedule", sha: "012345678", e2e: "skipped" },
      { id: 7, event: "schedule", sha: "012345678", e2e: "failure" },
    ]);
  });

  it("skips once the night has a green e2e, naming it, and reads no further run", async () => {
    const runs = [run(8, 0.5), run(7, 6, "workflow_dispatch", "fedcba9876543210")];
    const byRun = { 7: [e2e("success")], 8: [e2e("success")] };
    const seen = [];
    const decision = await decide({ self: 9, runs, jobsOf: async (id) => (seen.push(id), byRun[id]), now });
    expect(decision).toMatchObject({ run: false, why: "the night already has a green e2e (run 8 at 012345678)" });
    expect(seen).toEqual([8]);
  });

  it("ignores its own run and the runs of an earlier night", async () => {
    const runs = [run(9, 1), run(6, -1), run(5, 3)];
    const byRun = { 6: [e2e("success")], 5: [e2e("failure")] };
    const seen = [];
    const decision = await decide({ self: 9, runs, jobsOf: async (id) => (seen.push(id), byRun[id] ?? []), now });
    expect(decision.run).toBe(true);
    expect(seen).toEqual([5]);
  });

  it("runs when it is forced by hand, whatever the night already did", async () => {
    const byRun = { 8: [e2e("success")] };
    expect(await decide({ self: 9, runs: [run(8, 0.5)], jobsOf: jobOf(byRun), now, force: true })).toEqual({ run: true, why: "forced by hand", attempts: [] });
  });
});

// The captain's choice on LATT-893: at most two completed passes a night, and
// what merges after the second is tested the next night.
describe("nightly-due: two passes a night", () => {
  // Every way a run of the night can leave its e2e job.
  const outcomes = {
    green: [pass("success")],
    red: [pass("failure")],
    timedOutAfterTheMarker: [pass("timed_out")],
    cancelledAfterThePass: [pass("cancelled")],
    stoppedPartWay: [pass("failure", "skipped")],
    cancelledPartWay: [pass("cancelled", "skipped")],
    failedWithoutSteps: [e2e("failure")],
    skipped: [e2e("skipped")],
    noJob: [],
  };
  const completed = new Set(["green", "red", "timedOutAfterTheMarker", "cancelledAfterThePass"]);

  it("runs exactly while there is no green and fewer than two completed passes, for every night of up to four runs", async () => {
    expect(MAX_PASSES).toBe(2);
    let nights = [[]];
    for (let length = 0; length <= 4; length += 1) {
      for (const night of nights) {
        const byRun = Object.fromEntries(night.map((name, i) => [i + 1, outcomes[name]]));
        const runs = night.map((_, i) => run(i + 1, i)).reverse();
        const expected = !night.includes("green") && night.filter((name) => completed.has(name)).length < 2;
        const decision = await decide({ self: 99, runs, jobsOf: jobOf(byRun), now });
        expect(decision.run, night.join(", ")).toBe(expected);
      }
      nights = nights.flatMap((night) => Object.keys(outcomes).map((name) => [...night, name]));
    }
  });

  it("says why a third run skips, and still runs it when forced", async () => {
    const byRun = { 8: [pass("failure")], 7: [pass("failure")] };
    const runs = [run(8, 2), run(7, 0.5)];
    expect(await decide({ self: 9, runs, jobsOf: jobOf(byRun), now })).toMatchObject({ run: false, why: "the night already ran 2 full passes, neither green; later merges wait for the next night" });
    expect(await decide({ self: 9, runs, jobsOf: jobOf(byRun), now, force: true })).toMatchObject({ run: true });
  });
});

describe("nightly-due: the step summary", () => {
  it("says a skipped run's tick does not mean the scenario ran, and lists each run's e2e", () => {
    const text = summary({ run: false, why: "the night already has a green e2e (run 8 at 012345678)", attempts: [{ id: 8, event: "schedule", sha: "012345678", e2e: "success" }] }, now);
    expect(text).toContain("### Nightly e2e: skipped — the night already has a green e2e (run 8 at 012345678)");
    expect(text).toContain("| 8 | schedule | 012345678 | success |");
    expect(text).toContain("does not mean the scenario ran tonight");
  });

  it("says why a run goes ahead, and claims nothing about a skipped e2e", () => {
    const text = summary({ run: true, why: "no green e2e since 2026-11-29 18:00 UTC in its 2 runs", attempts: [] }, now);
    expect(text).toContain("### Nightly e2e: running — no green e2e since 2026-11-29 18:00 UTC in its 2 runs");
    expect(text).not.toContain("does not mean the scenario ran");
  });
});

// A green tick must never stand for a run whose e2e never ran, so the wiring
// that makes that true is checked here: the job gated on this script's
// decision, the file the script imports, and the way `force` reaches it.
describe("nightly-due: the workflow", () => {
  const workflow = () => readFileSync(new URL("../.github/workflows/nightly-e2e.yml", import.meta.url), "utf8");

  // Without this wiring no run counts as a pass and a red night runs all three crons.
  it("names the step the gate counts, and runs it only for a pass the nightly script finished", () => {
    expect(workflow()).toContain(`- name: ${PASS_STEP}\n        if: \${{ !cancelled() && steps.pass.outputs.complete == 'true' }}\n`);
    expect(workflow()).toMatch(/id: pass\n\s+timeout-minutes: 590\n\s+run: node scripts\/gpui-nightly\.mjs run\n/);
  });

  it("gates the e2e job on the decision the script wrote", () => {
    expect(workflow()).toContain("run: ${{ steps.due.outputs.run }}");
    expect(workflow()).toContain("if: needs.due.outputs.run == 'true'");
    expect(workflow()).toContain("run: node scripts/nightly-due.mjs");
  });

  it("checks out the script and the helper it imports (without it every night's gate dies and no e2e runs)", () => {
    expect(workflow()).toMatch(/sparse-checkout: \|\n\s+scripts\/nightly-due\.mjs\n\s+scripts\/lib\/util\.mjs\n/);
  });

  it("lets a dispatch force a covered night, which needs the input wired to the script", () => {
    expect(workflow()).toMatch(/workflow_dispatch:\n\s+inputs:\n\s+force:/);
    expect(workflow()).toContain("FORCE: ${{ inputs.force }}");
  });
});
