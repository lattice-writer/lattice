// @vitest-environment node
import { writeFileSync } from "node:fs";
import path from "node:path";
import { describe, expect, it, vi } from "vitest";
import { namedTests, parseNames } from "./named-tests.mjs";

const repo = path.resolve(import.meta.dirname, "..");

// Test names in libtest's and Vitest's own shapes, each given by one name.
const cargoTests = { alpha: "latex::build::alpha", beta: "papers::tests::beta", gamma: "gamma" };
const vitestFiles = { alpha: "src/platform/alpha.test.ts", beta: "scripts/beta.test.mjs", gamma: "src/gamma.test.tsx" };
const states = ["absent", "passes", "fails", "skipped"];
const keys = ["alpha", "beta", "gamma"];
const worlds = states.flatMap((a) => states.flatMap((b) => states.map((c) => ({ alpha: a, beta: b, gamma: c }))));
const asked = [...keys, "missing"];
const askedSets = Array.from({ length: 2 ** asked.length - 1 }, (_, bits) => asked.filter((_, index) => (bits + 1) & (1 << index)));

// Answers as `cargo test` does: a filter is a substring of a test's name, an
// ignored test is reported but not run, and matching nothing still exits 0.
const fakeCargo = (world) => (_command, args) => {
  const filters = args.slice(args.indexOf("--") + 1);
  const hit = keys.filter((key) => world[key] !== "absent" && filters.some((filter) => cargoTests[key].includes(filter)));
  const result = { passes: "ok", fails: "FAILED", skipped: "ignored, needs TeX" };
  const stdout = `\nrunning ${hit.length} tests\n${hit.map((key) => `test ${cargoTests[key]} ... ${result[world[key]]}\n`).join("")}`;
  return { status: hit.some((key) => world[key] === "fails") ? 101 : 0, stdout };
};

// As `vitest run`: it runs the files a filter is part of, fails when there are
// none, and passes a file whose tests are all skipped.
const fakeVitest = (world) => (_command, args) => {
  const report = args.find((arg) => arg.startsWith("--outputFile=")).slice("--outputFile=".length);
  const filters = args.slice(args.indexOf(`--outputFile=${report}`) + 1);
  const hit = keys.filter((key) => world[key] !== "absent" && filters.some((filter) => vitestFiles[key].includes(filter)));
  const status = { passes: "passed", fails: "failed", skipped: "skipped" };
  writeFileSync(report, JSON.stringify({ testResults: hit.map((key) => ({ name: path.join(repo, vitestFiles[key]), assertionResults: [{ status: status[world[key]] }] })) }));
  return { status: !hit.length || hit.some((key) => world[key] === "fails") ? 1 : 0, stdout: "" };
};

describe("named tests", () => {
  // Intent: a named run passes only when every name matched a test that ran and
  // none of those failed. Every state of three tests, and every set of names.
  it.each([
    ["cargo", fakeCargo],
    ["vitest", fakeVitest],
  ])("passes a %s run only when every name ran and passed", (kind, fake) => {
    const quiet = [vi.spyOn(console, "error").mockImplementation(() => {}), vi.spyOn(process.stdout, "write").mockImplementation(() => true)];
    const wrong = [];
    for (const world of worlds)
      for (const names of askedSets) {
        const passed = namedTests(kind, names.join(","), [], fake(world)) === 0;
        if (passed !== names.every((name) => world[name] === "passes")) wrong.push({ world, names, passed });
      }
    for (const spy of quiet) spy.mockRestore();
    expect(wrong.slice(0, 3)).toEqual([]);
  });

  // Intent: a name typed into a dispatch is never an option or shell text.
  it("refuses names that are not test names", () => {
    expect(parseNames(" latex::build::current, src/App.test.tsx ,")).toEqual(["latex::build::current", "src/App.test.tsx"]);
    for (const text of ["", " , ", "--include-ignored", "a,-t", "a b", "a;id", "$(id)", "`id`", "a|b", "a'b", 'a"b']) expect(() => parseNames(text), text).toThrow(/^named-tests:/);
  });
});
