// Intent: the captain's no-windows switch for the MacBook (LATT-111 part 2):
// ci:local runs as --headless with the reason, and every windowed command
// exits at once pointing to the Mac mini.
import { spawnSync } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { afterAll, describe, expect, it } from "vitest";
import { noWindows, setNoWindows } from "./no-windows.mjs";

const repo = path.resolve(import.meta.dirname, "../..");
const scratch = mkdtempSync(path.join(os.tmpdir(), "no-windows-test-"));
afterAll(() => rmSync(scratch, { recursive: true, force: true }));

const envFor = (name, on) => {
  const env = { ...process.env, LATTICE_NO_WINDOWS: undefined, LATTICE_NO_WINDOWS_FILE: path.join(scratch, name) };
  delete env.LATTICE_NO_WINDOWS;
  if (on) setNoWindows(true, env);
  return env;
};
const run = (command, args, env) => spawnSync(command, args, { cwd: repo, env, encoding: "utf8" });
// ci:local's default base is origin/main, which CI's test job does not have:
// it checks out one commit with no remote (scripts/shallow-tests.mjs), and
// ci:local then stops at `git merge-base`. HEAD resolves in every checkout,
// and --full plans every stage whatever the diff against it.
const ciLocalPlan = ["scripts/ci-local.mjs", "--plan", "--full", "--base", "HEAD"];

describe("the switch", () => {
  it("is a file that on and off create and remove, and LATTICE_NO_WINDOWS overrides it", () => {
    const env = envFor("file", false);
    expect(noWindows(env)).toBe(false);
    setNoWindows(true, env);
    expect(noWindows(env)).toBe(true);
    expect(noWindows({ ...env, LATTICE_NO_WINDOWS: "0" })).toBe(false);
    setNoWindows(false, env);
    expect(noWindows(env)).toBe(false);
    expect(noWindows({ ...env, LATTICE_NO_WINDOWS: "1" })).toBe(true);
  });
});

describe("with the switch on", () => {
  const env = envFor("on", true);
  const refusing = [
    ["gpui/script/e2e", ["gpui/script/e2e"]],
    ["gpui-main-baseline", ["scripts/gpui-main-baseline.mjs"]],
    ["gpui-e2e-light", ["scripts/gpui-e2e-light.mjs"]],
    ["perf-bench", ["scripts/perf-bench.mjs", "--smoke"]],
    ["perf-lab", ["scripts/perf-lab.mjs", "run"]],
    ["shoot", ["scripts/shoot.mjs", "--out", path.join(scratch, "shots")]],
  ];
  for (const [name, [file, ...args]] of refusing) {
    it(`${name} exits 1 and names the Mac mini`, () => {
      const result = file.endsWith(".mjs") ? run("node", [file, ...args], env) : run("bash", [file, ...args], env);
      expect(result.status).toBe(1);
      expect(result.stderr).toContain(`${name}: refused`);
      expect(result.stderr).toContain("Mac mini");
    });
  }

  it("runs ci:local as --headless and says why, without the windowed stages", () => {
    const result = run("node", ciLocalPlan, env);
    expect(result.status).toBe(0);
    expect(result.stdout).toContain("no-windows switch is on");
    expect(result.stdout).toMatch(/skip \(opens windows; --headless\)/);
  });

  it("leaves ci:local alone with the switch off", () => {
    const result = run("node", ciLocalPlan, envFor("off", false));
    expect(result.status).toBe(0);
    expect(result.stdout).not.toContain("no-windows switch");
    expect(result.stdout).not.toContain("opens windows; --headless");
    expect(result.stdout).toMatch(/^ {2}gpui-e2e +(?!skip)/m);
  });
});
