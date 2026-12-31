import { spawnSync } from "node:child_process";
import path from "node:path";
import { describe, expect, it } from "vitest";

// The pins and the judgement live in the script, which the commit hook runs on
// the staged files; this runs it on every source file.
describe("react compiler bailout guard", () => {
  it("keeps every source file at its bailout pin", { timeout: 120_000 }, () => {
    const repo = path.resolve(__dirname, "../..");
    const run = spawnSync(process.execPath, ["scripts/react-compiler-guard.mjs"], { cwd: repo, encoding: "utf8" });
    expect(run.status, run.stderr).toBe(0);
  });
});
