// @vitest-environment node
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";
import { COMPILED_SOURCES, COMPILE_INPUTS, includedPaths } from "./ci-compile-inputs.mjs";
import { ciTier } from "./ci-tier.mjs";

// Intent: a pull request skips gpui.yml's compile checks only when it changes
// nothing the compiler reads, so every file a build script or an include macro
// reads has to turn them on. The build scripts are named here so that a change
// to one runs this file (ci-tier.mjs's testReadPaths).
const BUILD_SCRIPTS = [
  "gpui/crates/lattice-gpui/build.rs",
  "gpui/crates/lattice-i18n/build.rs",
  "gpui/crates/lattice-ui/build.rs",
  "src-tauri/lattice-core/build.rs",
];

const repo = path.resolve(import.meta.dirname, "..");
const tracked = (...specs) => execFileSync("git", ["ls-files", "-z", ...specs], { cwd: repo, encoding: "utf8", maxBuffer: 64 * 1024 * 1024 }).split("\0").filter(Boolean);
const read = (file) => readFileSync(path.join(repo, file), "utf8");
const compiles = (...files) => ciTier(files).compile;

describe("what gpui.yml's compile checks read", () => {
  it("names every build script of the compiled crates", () => {
    expect(tracked(":(glob)gpui/crates/*/build.rs", ":(glob)gpui/compat/*/*/build.rs", ":(glob)src-tauri/lattice-*/build.rs")).toEqual(BUILD_SCRIPTS);
  });

  it("counts every path a build script reads", () => {
    const missed = [];
    for (const script of BUILD_SCRIPTS) {
      for (const [, literal] of read(script).matchAll(/(?:\.join\(|\.file\(|rerun-if-changed=)\s*"?([^"(){}]+)"/g)) {
        const target = path.posix.join(path.posix.dirname(script), literal);
        if (!existsSync(path.join(repo, target))) continue;
        // lattice-gpui takes only the notes' *.json; their TypeScript test
        // beside them is not read.
        missed.push(...tracked(target).filter((file) => !file.endsWith(".test.ts") && !COMPILE_INPUTS.test(file)));
      }
    }
    expect(missed).toEqual([]);
  });

  it("can tell the path of every include in the compiled crates", () => {
    const unread = tracked(...COMPILED_SOURCES).flatMap((source) => includedPaths(source, read(source)).unread.map((call) => `${source}: ${call}`));
    expect(unread).toEqual([]);
  });

  it("finds no include in the vendored patches that leaves them, beyond their own tests'", () => {
    const outside = tracked("gpui/patches/*.rs").flatMap((source) =>
      includedPaths(source, read(source)).targets.map(({ target }) => target).filter((target) => !target.startsWith("gpui/patches/")),
    );
    // Upstream's test code, which a dependency never compiles.
    expect(outside.sort()).toEqual(["gpui/README.md", "gpui/examples/fixtures/test.md", "gpui/themes/aurora.json"]);
  });

  it.each([
    ["Rust", "gpui/crates/lattice-gpui/src/main.rs"],
    ["a shared crate's Rust", "src-tauri/lattice-core/src/lib.rs"],
    ["a manifest", "gpui/Cargo.toml"],
    ["the lockfile", "gpui/Cargo.lock"],
    ["the toolchain", "gpui/rust-toolchain.toml"],
    ["release notes (build.rs)", "src/release-notes/0.40.1.json"],
    ["the native catalog (build.rs)", "gpui/crates/lattice-i18n/locales/zh-CN/pdf.po"],
    ["the classic catalog (include_str!)", "src/locales/zh-CN/messages.po"],
    ["a TypeScript table (include_str!)", "src/papers/venues.ts"],
    ["a manifest-relative include", "NOTICE"],
    ["a template under a concat! prefix", "src-tauri/templates/tutorial/main.tex"],
    ["a shared crate's included file", "design-system/themes/nord.lattice-theme.json"],
    ["the workflow itself", ".github/workflows/gpui.yml"],
  ])("compiles for %s", (_, file) => {
    expect(compiles(file)).toBe(true);
  });

  // Each reaches the GPUI app's build or e2e, and none reaches the compiler.
  it.each([
    "src/editor/markdown/markdown-editor.tsx",
    "gpui/islands/vite.config.ts",
    "scripts/gpui-e2e-known-failures.json",
    "design-system/screens/README.md",
    "gpui/docs/markdown.md",
  ])("does not compile for %s", (file) => {
    expect(compiles(file)).toBe(false);
  });
});
