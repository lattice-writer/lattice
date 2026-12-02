// @vitest-environment node
import { existsSync, lstatSync, mkdirSync, mkdtempSync, readlinkSync, rmSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { linkGpuiTarget, outputPaths } from "./build-root.mjs";

let scratch, repo, root;

beforeEach(() => {
  scratch = mkdtempSync(path.join(os.tmpdir(), "build-root-"));
  repo = path.join(scratch, "checkout");
  root = path.join(scratch, "ssd", "targets", "LATA-1");
  mkdirSync(path.join(repo, "gpui"), { recursive: true });
});
afterEach(() => rmSync(scratch, { recursive: true, force: true }));

describe("outputPaths", () => {
  it("keeps today's in-checkout paths without LATTICE_BUILD_ROOT", () => {
    expect(outputPaths(repo, {})).toEqual({
      root: null,
      tmp: path.join(repo, ".tmp"),
      windowsTarget: path.join(repo, ".tmp", "windows-target"),
      gpuiTarget: path.join(repo, "gpui", "target"),
    });
  });

  it("puts every output under the root, the Windows and macOS builds apart", () => {
    const paths = outputPaths(repo, { LATTICE_BUILD_ROOT: root });
    expect(paths).toEqual({
      root,
      tmp: path.join(root, "tmp"),
      windowsTarget: path.join(root, "windows-target"),
      gpuiTarget: path.join(root, "gpui-target"),
    });
    expect(paths.windowsTarget).not.toBe(paths.gpuiTarget);
    for (const dir of [paths.tmp, paths.windowsTarget, paths.gpuiTarget]) expect(dir.startsWith(`${root}${path.sep}`)).toBe(true);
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

describe("linkGpuiTarget", () => {
  const link = () => path.join(repo, "gpui", "target");

  it("does nothing without a root", () => {
    expect(linkGpuiTarget(repo, {})).toBeNull();
    expect(existsSync(link())).toBe(false);
  });

  it("links gpui/target to the root's gpui-target", () => {
    expect(linkGpuiTarget(repo, { LATTICE_BUILD_ROOT: root })).toBeNull();
    expect(lstatSync(link()).isSymbolicLink()).toBe(true);
    expect(readlinkSync(link())).toBe(path.join(root, "gpui-target"));
    expect(existsSync(path.join(root, "gpui-target"))).toBe(true);
  });

  it("recreates the directory behind a link whose root was cleaned", () => {
    linkGpuiTarget(repo, { LATTICE_BUILD_ROOT: root });
    rmSync(root, { recursive: true, force: true });
    expect(linkGpuiTarget(repo, { LATTICE_BUILD_ROOT: root })).toBeNull();
    expect(existsSync(path.join(root, "gpui-target"))).toBe(true);
  });

  it("recreates a cleaned root's directory after the variable is unset too", () => {
    linkGpuiTarget(repo, { LATTICE_BUILD_ROOT: root });
    rmSync(root, { recursive: true, force: true });
    expect(linkGpuiTarget(repo, {})).toBeNull();
    expect(existsSync(path.join(root, "gpui-target"))).toBe(true);
    mkdirSync(path.join(link(), "release"), { recursive: true });
    expect(existsSync(path.join(root, "gpui-target", "release"))).toBe(true);
  });

  it("leaves a real gpui/target alone and says so", () => {
    mkdirSync(link());
    expect(linkGpuiTarget(repo, { LATTICE_BUILD_ROOT: root })).toMatch(/is a directory/);
    expect(lstatSync(link()).isSymbolicLink()).toBe(false);
  });
});
