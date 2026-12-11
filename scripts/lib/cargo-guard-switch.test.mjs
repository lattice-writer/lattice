// Intent: the captain's ask (LATT-199, part shared-windows-tree) for a
// per-machine switch that guards new Lattice worktrees against plain cargo,
// like the no-windows switch, while other projects' checkouts run as before.
// @vitest-environment node
import { spawnSync } from "node:child_process";
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, utimesSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { afterEach, describe, expect, it } from "vitest";
import { guardedDirs, setCargoGuard, switchFile, userRustcWrapper } from "./cargo-guard-switch.mjs";

const scratches = [];
afterEach(() => scratches.splice(0).forEach((dir) => rmSync(dir, { recursive: true, force: true })));

const ago = (seconds) => {
  const at = Date.now() / 1000 - seconds;
  return [at, at];
};

/** A machine: a worktrees folder with an old and a new Lattice worktree and another project's, plus the switch's own env. */
function machine() {
  const root = realpathSync(mkdtempSync(path.join(os.tmpdir(), "cargo-guard-switch-")));
  scratches.push(root);
  const worktrees = path.join(root, "worktrees");
  const lattice = (name, bornSecondsAgo) => {
    const dir = path.join(worktrees, name);
    mkdirSync(path.join(dir, "scripts"), { recursive: true });
    mkdirSync(path.join(dir, "gpui"), { recursive: true });
    writeFileSync(path.join(dir, "scripts", "run-worktree-cargo-guard.mjs"), "console.log(['guard', ...process.argv.slice(2)].join(' '));\n");
    writeFileSync(path.join(dir, ".git"), "gitdir: elsewhere\n");
    utimesSync(path.join(dir, ".git"), ...ago(bornSecondsAgo));
    return dir;
  };
  const oldTree = lattice("old", 3600);
  const newTree = lattice("new", -3600); // made after the switch goes on
  const other = path.join(worktrees, "blog");
  mkdirSync(path.join(other, "src"), { recursive: true });
  const env = { ...process.env, LATTICE_CARGO_GUARD_FILE: path.join(root, "config", "cargo-guard"), LATTICE_ALLOW_LOCAL_CARGO: "", RUSTC_WRAPPER: "" };
  return { root, worktrees, oldTree, newTree, other, env, home: path.join(root, "home") };
}

// The wrapper is a POSIX shell script for cargo's rustc wrapper, and Node on
// Windows has no `sh` on its PATH.
describe.skipIf(process.platform === "win32")("the cargo-guard switch", () => {
  const wrapperOf = (m) => path.join(m.worktrees, ".cargo", "lattice-guard-rustc-wrapper.sh");
  const call = (m, cwd, env = {}) => spawnSync("sh", [wrapperOf(m), "echo", "through"], { cwd, encoding: "utf8", env: { ...m.env, ...env } });

  it("refuses plain cargo in a Lattice worktree made after it went on, and only there", () => {
    const m = machine();
    setCargoGuard(true, { dirs: [m.worktrees], env: m.env, home: m.home });
    expect(call(m, path.join(m.newTree, "gpui")).stdout.trim()).toBe("guard refuse echo through");
    expect(call(m, m.oldTree).stdout.trim()).toBe("through");
    expect(call(m, path.join(m.other, "src")).stdout.trim()).toBe("through");
    expect(call(m, m.root).stdout.trim()).toBe("through");
  });

  it("guards a worktree already in use under --all", () => {
    const m = machine();
    setCargoGuard(true, { dirs: [m.worktrees], everyWorktree: true, env: m.env, home: m.home });
    expect(call(m, m.oldTree).stdout.trim()).toBe("guard refuse echo through");
  });

  it("lifts for one command under LATTICE_ALLOW_LOCAL_CARGO, and stops at once on off", () => {
    const m = machine();
    setCargoGuard(true, { dirs: [m.worktrees], env: m.env, home: m.home });
    expect(call(m, m.newTree, { LATTICE_ALLOW_LOCAL_CARGO: "1" }).stdout.trim()).toBe("through");
    const config = path.join(m.worktrees, ".cargo", "config.toml");
    const saved = readFileSync(config, "utf8");
    setCargoGuard(false, { env: m.env, home: m.home });
    expect(existsSync(switchFile(m.env))).toBe(false);
    expect(existsSync(config)).toBe(false);
    // The wrapper left behind by an off that could not delete it passes through.
    mkdirSync(path.dirname(config), { recursive: true });
    writeFileSync(config, saved);
    setCargoGuard(true, { dirs: [m.worktrees], env: m.env, home: m.home });
    rmSync(switchFile(m.env));
    expect(call(m, m.newTree).stdout.trim()).toBe("through");
  });

  it("keeps running the wrapper the user's Cargo config names for everything it does not guard", () => {
    const m = machine();
    mkdirSync(path.join(m.home, ".cargo"), { recursive: true });
    const sccache = path.join(m.root, "fake-sccache");
    writeFileSync(sccache, '#!/bin/sh\necho "sccache $*"\n');
    chmodSync(sccache, 0o755);
    writeFileSync(path.join(m.home, ".cargo", "config.toml"), `[build]\njobs = 4\nrustc-wrapper = "${sccache}"\n`);
    expect(userRustcWrapper(m.home, { ...m.env })).toBe(sccache);
    setCargoGuard(true, { dirs: [m.worktrees], env: m.env, home: m.home });
    expect(call(m, path.join(m.other, "src")).stdout.trim()).toBe("sccache echo through");
    expect(call(m, m.newTree).stdout.trim()).toBe("guard refuse echo through");
  });

  it("records the folders it wrote, and leaves a Cargo config it did not write alone", () => {
    const m = machine();
    mkdirSync(path.join(m.worktrees, ".cargo"));
    writeFileSync(path.join(m.worktrees, ".cargo", "config.toml"), "[build]\njobs = 2\n");
    const result = setCargoGuard(true, { dirs: [m.worktrees], env: m.env, home: m.home });
    expect(result.dirs).toEqual([]);
    expect(readFileSync(path.join(m.worktrees, ".cargo", "config.toml"), "utf8")).toBe("[build]\njobs = 2\n");
    rmSync(path.join(m.worktrees, ".cargo", "config.toml"));
    expect(setCargoGuard(true, { dirs: [m.worktrees], env: m.env, home: m.home }).dirs).toEqual([m.worktrees]);
    expect(guardedDirs(m.env)).toEqual([m.worktrees]);
  });
});
