// @vitest-environment node
// Intent: the two steps of ci:local together run exactly what one whole run runs and print the same trailer.
import { describe, expect, it } from "vitest";
import { finish, modeStages, noWindowsGate, windowedLeft, coverFor, trailerFor } from "./ci-local-mode.mjs";
import { localStages, windowedRefusal } from "./ci-local.mjs";
import { ciTier } from "./ci-tier.mjs";

// A GPUI source change whose e2e picks the smoke flow and the pdf module.
const files = ["gpui/crates/lattice-gpui/src/main.rs"];
const tier = ciTier(files, { full: false, selector: true, inertKnown: false });
const e2e = { full: false, modules: ["pdf"], why: {}, fullBecause: [] };
const install = { name: "install", why: "install", command: "pnpm", args: ["install"], timeout: 1 };
const lock = (stage) => ({ ...stage, locked: true });
const all = [install, ...localStages(tier, files, "HEAD", e2e)];
const ran = (stages) => stages.filter((stage) => !stage.skip).map((stage) => stage.name);

describe("modeStages", () => {
  it("splits the whole run's stages into two disjoint halves that add up to it", () => {
    const whole = ran(modeStages(all, "whole", lock));
    const headless = ran(modeStages(all, "headless", lock));
    const windowed = ran(modeStages(all, "windowed", lock));
    expect(windowed).toEqual(["gpui-e2e"]);
    expect(headless).not.toContain("gpui-e2e");
    expect([...headless, ...windowed].sort()).toEqual([...whole].sort());
    expect(new Set([...headless, ...windowed]).size).toBe(whole.length);
  });
  it("runs no install or build in the windowed step, and locks its e2e", () => {
    const windowed = modeStages(all, "windowed", lock);
    expect(windowed.map((stage) => stage.name)).toEqual(["gpui-e2e"]);
    expect(windowed[0].locked).toBe(true);
  });
  it("knows when no window stage is left", () => {
    expect(windowedLeft(all)).toBe(true);
    expect(windowedLeft(all.filter((stage) => stage.name !== "gpui-e2e"))).toBe(false);
    expect(windowedLeft([{ name: "gpui-e2e", skip: "comments only" }])).toBe(false);
  });
});

describe("the trailer", () => {
  it("names the stages and e2e modules a GPUI change covers", () => {
    const cover = coverFor(tier, { e2e, webkit: false }, null);
    expect(trailerFor("0123456789ab", cover)).toBe("CI-local: macos 0123456789ab gpui e2e=smoke+pdf");
  });
});

describe("finish", () => {
  const clean = { clean: true, tree: "aaaaaaaaaaaa" };
  it("records a headless pass only for a tree clean before and after", () => {
    expect(finish({ mode: "headless", left: true, start: clean, end: clean })).toBe("record");
    expect(finish({ mode: "headless", left: true, start: { ...clean, clean: false }, end: clean })).toBe("commit");
    expect(finish({ mode: "headless", left: true, start: clean, end: { ...clean, tree: "bbbbbbbbbbbb" } })).toBe("moved");
  });
  it("prints the trailer of a headless run that has no window stage, and of a whole run", () => {
    expect(finish({ mode: "headless", left: false, start: clean, end: clean })).toBe("trailer");
    expect(finish({ mode: "whole", left: true, start: { ...clean, clean: false }, end: { ...clean, tree: "bbbbbbbbbbbb" } })).toBe("trailer");
    expect(finish({ mode: "whole", left: true, start: clean, end: { ...clean, clean: false } })).toBe("commit");
  });
  it("prints the windowed trailer only for the tree it started on, clean", () => {
    expect(finish({ mode: "windowed", left: true, start: clean, end: clean })).toBe("trailer");
    expect(finish({ mode: "windowed", left: true, start: clean, end: { ...clean, tree: "bbbbbbbbbbbb" } })).toBe("moved");
    expect(finish({ mode: "windowed", left: true, start: { ...clean, clean: false }, end: clean })).toBe("moved");
  });
});

describe("noWindowsGate", () => {
  const on = { LATTICE_NO_WINDOWS: "1" };
  it("refuses --windowed before any stage while the switch is on", () => {
    const gate = noWindowsGate({ headless: false, windowed: true }, on);
    expect(gate.refusal).toMatch(/ci:local --windowed: refused, this computer's no-windows switch is on/);
    expect(gate.refusal).toMatch(/Mac mini/);
    expect(gate.refusal).toContain("pnpm ci:local there, or --headless and then --windowed in one checkout on that Mac");
    expect(gate.refusal).toContain("--windowed --from <the handover folder");
  });
  it("turns a whole run into --headless and leaves --headless alone", () => {
    expect(noWindowsGate({ headless: false, windowed: false }, on)).toMatchObject({ headless: true });
    expect(noWindowsGate({ headless: true, windowed: false }, on).note).toBeUndefined();
  });
  it("changes nothing while the switch is off", () => {
    expect(noWindowsGate({ headless: false, windowed: true }, { LATTICE_NO_WINDOWS: "0" })).toEqual({ headless: false });
  });
});

describe("windowedRefusal under --windowed --from --plan", () => {
  // Intent: --plan on an accepted handover folder runs only the acceptance check (docs/agent-validation.md).
  const args = { start: { clean: true, tree: "ffffffffffff" }, trailer: "CI-local: macos ffffffffffff rust gpui e2e=smoke", all, left: true };
  it("does not ask for the local record that only the install writes", async () => {
    expect(await windowedRefusal({ ...args, planned: true })).toBeNull();
  });
  it("still refuses a tree with no local record when nothing was accepted", async () => {
    expect(await windowedRefusal(args)).toMatch(/no headless pass is recorded for tree ffffffffffff/);
  });
});
