// @vitest-environment node
import path from "node:path";
import { describe, expect, it } from "vitest";
import { outputPaths } from "./build-root.mjs";

const repo = "/work/checkout";
const root = "/ssd/targets/LATA-1";

describe("outputPaths", () => {
  it("keeps today's in-checkout paths without LATTICE_BUILD_ROOT", () => {
    expect(outputPaths(repo, {})).toEqual({ root: null, handover: path.join(repo, ".tmp", "handover"), tmp: path.join(repo, ".tmp") });
  });

  it("puts every output under the root", () => {
    expect(outputPaths(repo, { LATTICE_BUILD_ROOT: root })).toEqual({ root, handover: path.join(root, "handover"), tmp: path.join(root, "tmp") });
  });

  it("treats an empty LATTICE_BUILD_ROOT as unset", () => {
    expect(outputPaths(repo, { LATTICE_BUILD_ROOT: "" }).root).toBeNull();
  });

  it("refuses a relative root", () => {
    expect(() => outputPaths(repo, { LATTICE_BUILD_ROOT: "ssd/root" })).toThrow(/absolute/);
  });
});
