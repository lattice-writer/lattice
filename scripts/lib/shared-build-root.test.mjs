// @vitest-environment node
import { describe, expect, it } from "vitest";
import { sharedBuildRoot } from "./shared-build-root.mjs";

describe("sharedBuildRoot", () => {
  it("is the macOS caches folder's lattice-gpui-build, which the Mac mini links to its external disk", () => {
    expect(sharedBuildRoot({}, "darwin", "/Users/leo")).toBe("/Users/leo/Library/Caches/lattice-gpui-build");
  });

  it("follows XDG_CACHE_HOME elsewhere, else ~/.cache", () => {
    expect(sharedBuildRoot({ XDG_CACHE_HOME: "/xdg" }, "linux", "/home/leo")).toBe("/xdg/lattice-gpui-build");
    expect(sharedBuildRoot({}, "linux", "/home/leo")).toBe("/home/leo/.cache/lattice-gpui-build");
  });

  it("lets LATTICE_GPUI_BUILD_DIR win, made absolute", () => {
    expect(sharedBuildRoot({ LATTICE_GPUI_BUILD_DIR: "/ssd/build" }, "darwin", "/Users/leo")).toBe("/ssd/build");
  });
});
