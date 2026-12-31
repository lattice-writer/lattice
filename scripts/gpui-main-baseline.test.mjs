import { execFileSync, spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { describe, expect, it } from "vitest";
import { parse } from "yaml";
import { baselineDir, chunkModules, chunkResult, mergeChunks, mergeQuits, parseE2e, parseGate, shardArgs } from "./gpui-main-baseline.mjs";

const repo = path.resolve(import.meta.dirname, "..");

// The main-baseline cache is macOS-only tooling, and its paths are POSIX ones.
describe.skipIf(process.platform === "win32")("gpui-main-baseline", () => {
  it("reads the gate's stage lines", () => {
    const output = [
      "gate:changed: 0 changed file(s) against abc (abc123456)",
      "  lint       ok          12.3 s  (oxlint with the warning cap)",
      "  knip       FAILED       8.0 s  (unused files, exports and dependencies)",
      "    | Unused exports (2)",
      "  vitest     TIMED OUT after 900 s  901.0 s  (related tests)",
      "  i18n       skipped  (no source or catalog changed)",
      "gate:changed: 2 stage(s) failed",
    ].join("\n");
    expect(parseGate(output).map((stage) => [stage.name, stage.verdict])).toEqual([
      ["lint", "ok"],
      ["knip", "failed"],
      ["vitest", "failed"],
      ["i18n", "skipped"],
    ]);
  });

  it("names the failing e2e steps", () => {
    const result = { passed: false, steps: [{ step: "a", passed: true }, { step: "⌘, opens Settings", passed: false }] };
    expect(parseE2e(result)).toEqual({ passed: false, total: 2, failing: ["⌘, opens Settings"] });
    expect(parseE2e({ error: "boom" })).toMatchObject({ passed: false, error: "boom" });
    expect(parseE2e(null)).toMatchObject({ passed: false, error: "no result was written" });
  });

  it("keeps the steps a scenario recorded before it stopped", () => {
    const result = {
      passed: false,
      error: "the file did not open in an editor",
      steps: [
        { step: "a", passed: true },
        { step: "the e2e scenario runs to its end", passed: false },
      ],
    };
    expect(parseE2e(result)).toEqual({
      passed: false,
      total: 2,
      failing: ["the e2e scenario runs to its end"],
      error: "the file did not open in an editor",
    });
  });

  it("writes under the shared build directory", () => {
    expect(baselineDir({ LATTICE_GPUI_BUILD_DIR: "/x" })).toBe("/x/main-baseline");
  });
});

describe("gpui-main-baseline: the e2e in chunks", () => {
  it("splits the modules into contiguous chunks of near-equal size, every module once", () => {
    const modules = Array.from({ length: 106 }, (_, index) => `m${index}`);
    const chunks = chunkModules(modules, 6);
    expect(chunks.map((chunk) => chunk.length)).toEqual([18, 18, 18, 18, 18, 16]);
    expect(chunks.flat()).toEqual(modules);
    expect(chunkModules(["a", "b"], 6)).toEqual([["a"], ["b"]]);
  });

  it("merges the chunks into one result, a step failing when it failed in any chunk", () => {
    const smoke = (passed) => ({ step: "open", passed, module: undefined });
    const merged = mergeChunks([
      { passed: true, steps: [smoke(true), { step: "a1", passed: true, module: "a" }] },
      { passed: false, steps: [smoke(false), { step: "b1", passed: false, module: "b" }] },
    ]);
    expect(merged.passed).toBe(false);
    expect(merged.steps.map((step) => [step.step, step.passed])).toEqual([["open", false], ["a1", true], ["b1", false]]);
    expect(merged.error).toBeUndefined();
    expect(mergeChunks([{ passed: true, steps: [smoke(true)] }, { passed: true, steps: [smoke(true)] }]).passed).toBe(true);
  });

  it("fails closed on a chunk with no result or an error, such as one that never got the lock", () => {
    const merged = mergeChunks([{ passed: true, steps: [] }, null, { error: "the in-app lock was not free within 90 min" }]);
    expect(merged).toMatchObject({ passed: false, error: "chunk 2 wrote no result; chunk 3: the in-app lock was not free within 90 min" });
  });

  it("reads a chunk's result only when that run wrote it, and never past a lock give-up", () => {
    const pass = JSON.stringify({ passed: true, steps: [] });
    expect(chunkResult({ status: "ok", code: 0 }, pass)).toEqual({ passed: true, steps: [] });
    expect(chunkResult({ status: "failed", code: 75 }, pass)).toEqual({ error: "the in-app lock was not free in time" });
    expect(chunkResult({ status: "failed", code: 101 }, null).error).toMatch(/exited with 101 and wrote no result/);
    expect(chunkResult({ status: "timed out", code: null }, null).error).toMatch(/exited with timed out/);
    expect(chunkResult({ status: "ok", code: 0 }, null)).toBeNull();
    expect(chunkResult({ status: "failed", code: 1 }, "{").error).toMatch(/not JSON/);
  });

  it("says why a chunk wrote no result, with the home folder left out", () => {
    const output = `inapp-lock: taken by x\ngpui/script/e2e: refused, a system dialog holds the front, see ${os.homedir()}/log\n`;
    expect(chunkResult({ status: "failed", code: 1, output }, null).error).toBe(
      "the chunk exited with 1 and wrote no result (last line: gpui/script/e2e: refused, a system dialog holds the front, see ~/log)",
    );
  });

  it("adds up the save-on-quit checks: saved only if every chunk saved", () => {
    expect(mergeQuits(["saved", "saved"])).toBe("saved");
    expect(mergeQuits(["saved", "lost", "unknown"])).toBe("lost");
    expect(mergeQuits(["saved", "unknown"])).toBe("unknown");
    expect(mergeQuits([])).toBe("unknown");
  });
});

// Intent: the whole Linux e2e is built once and run as three shares side by
// side, and no failed, interrupted or resultless share counts as a pass.
describe.skipIf(process.platform === "win32")("gpui.yml's Linux e2e shares", () => {
  it("gives every module to exactly one share, and the smoke flow to the first", () => {
    for (let total = 3; total <= 200; total += 1) {
      const modules = Array.from({ length: total }, (_, index) => `m${index}`);
      const shares = [1, 2, 3].map((index) => shardArgs(index, 3, modules));
      expect(shares.flatMap((args) => args[1].split(",")).sort(), `${total} modules`).toEqual([...modules].sort());
      expect(shares.map((args) => args.slice(2))).toEqual([[], ["--smoke", "open"], ["--smoke", "open"]]);
    }
  });

  it("refuses a share that would run no module", () => {
    expect(() => shardArgs(3, 3, ["a", "b"])).toThrow("no module");
    expect(() => shardArgs(4, 3, ["a", "b", "c"])).toThrow("no share 4 of 3");
  });

  it("prints the flags the workflow passes to the app", () => {
    const out = execFileSync(process.execPath, [path.join(repo, "scripts/gpui-main-baseline.mjs"), "--shard", "2/3"], { encoding: "utf8" });
    expect(out).toMatch(/^--only [a-z0-9_]+(,[a-z0-9_]+)* --smoke open\n$/);
  });

  it("reports a pass only when the build and every share succeeded", () => {
    const job = parse(readFileSync(path.join(repo, ".github/workflows/gpui.yml"), "utf8")).jobs["linux-verdict"];
    const results = ["success", "failure", "cancelled", "skipped"];
    const passed = results.flatMap((BUILD) =>
      results.filter((SHARDS) => spawnSync("bash", ["-e", "-c", job.steps[0].run], { env: { PATH: process.env.PATH, BUILD, SHARDS } }).status === 0).map((SHARDS) => [BUILD, SHARDS]),
    );
    expect(passed).toEqual([["success", "success"]]);
    expect(job.needs).toEqual(["changes", "linux", "linux-shard"]);
    expect(job.steps[0].env).toEqual({ BUILD: "${{ needs.linux.result }}", SHARDS: "${{ needs.linux-shard.result }}" });
  });
});
