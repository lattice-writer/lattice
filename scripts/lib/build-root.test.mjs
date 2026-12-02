// @vitest-environment node
import path from "node:path";
import { describe, expect, it } from "vitest";
import { outputPaths } from "./build-root.mjs";

const repo = "/work/checkout";
const root = "/ssd/targets/LATA-1";

describe("outputPaths", () => {
  it("keeps today's in-checkout paths without LATTICE_BUILD_ROOT", () => {
    expect(outputPaths(repo, {})).toEqual({ root: null, tmp: path.join(repo, ".tmp"), windowsTarget: path.join(repo, ".tmp", "windows-target") });
  });

  it("puts every output under the root, the Windows build in a tree of its own", () => {
    expect(outputPaths(repo, { LATTICE_BUILD_ROOT: root })).toEqual({ root, tmp: path.join(root, "tmp"), windowsTarget: path.join(root, "windows-target") });
  });

  it("lets LATTICE_WINDOWS_TARGET_DIR win, with or without a root", () => {
    expect(outputPaths(repo, { LATTICE_WINDOWS_TARGET_DIR: "/w" }).windowsTarget).toBe("/w");
    expect(outputPaths(repo, { LATTICE_BUILD_ROOT: root, LATTICE_WINDOWS_TARGET_DIR: "/w" }).windowsTarget).toBe("/w");
  });

  it("treats an empty LATTICE_BUILD_ROOT as unset", () => {
    expect(outputPaths(repo, { LATTICE_BUILD_ROOT: "" }).root).toBeNull();
  });

  it("refuses a relative root or Windows target", () => {
    expect(() => outputPaths(repo, { LATTICE_BUILD_ROOT: "ssd/root" })).toThrow(/absolute/);
    expect(() => outputPaths(repo, { LATTICE_WINDOWS_TARGET_DIR: "w" })).toThrow(/absolute/);
  });
});
