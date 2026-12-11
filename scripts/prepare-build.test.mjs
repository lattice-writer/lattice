import { describe, expect, it } from "vitest";
import { buildPreparationPlan } from "./prepare-build.mjs";

describe("Tauri package preparation profiles", () => {
  it("stages the development runtimes for debug packages", () => {
    expect(buildPreparationPlan("true")).toEqual({
      profile: "debug",
      scripts: ["prepare:runtime:dev", "build"],
    });
  });

  it("stages the pinned runtimes for release packages", () => {
    const expected = {
      profile: "release",
      scripts: ["prepare:runtime", "build"],
    };
    expect(buildPreparationPlan("false")).toEqual(expected);
    // Tauri CLI 2.11 currently omits the documented false value in release
    // hooks, so absence must retain the release default.
    expect(buildPreparationPlan(undefined)).toEqual(expected);
  });

  it("rejects ambiguous profile signals", () => {
    expect(() => buildPreparationPlan("1")).toThrow("Invalid TAURI_ENV_DEBUG value: 1");
  });

  // Intent: LATT-282 windows-agent. The Windows installer carries the pinned
  // Synara runtime like every other target, so it takes the same steps.
  it("prepares the same runtimes for a Windows package as for any other", () => {
    for (const signal of [undefined, "false"]) {
      expect(buildPreparationPlan(signal).scripts).toEqual(["prepare:runtime", "build"]);
    }
    expect(buildPreparationPlan("true").scripts).toEqual(["prepare:runtime:dev", "build"]);
  });
});
