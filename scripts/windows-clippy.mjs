#!/usr/bin/env node
/**
 * `node scripts/windows-clippy.mjs`: the GPUI workspace compiled and linted
 * for the Windows target from a Mac, with the lint gpui.yml's Windows job
 * runs (`cargo clippy --workspace --all-targets --locked -- -D warnings`)
 * here in the dev profile, where CI adds `--release` to share the build's
 * artifacts. A `#[cfg(not(target_os = "macos"))]` item that nothing lints on
 * a Mac — an unused import, dead code, an item after a test module — fails
 * here in minutes instead of on a long dispatch (lattice#1445, #1447).
 *
 * It needs `cargo-xwin` (`cargo install cargo-xwin`), which fetches the MSVC
 * CRT and headers into `~/Library/Caches/cargo-xwin` on a Mac (its
 * `~/.cache/cargo-xwin` on Linux) on first use. `ci:local` skips this stage,
 * with that reason, when the command is not on PATH.
 *
 * Two stand-ins go on PATH for the run, because the Mac has neither and a
 * check never links:
 *   llvm-rc  writes an empty `.res` for embed-resource's invocation (gpui's
 *            Windows manifest), which is enough for `cargo check`/`clippy`.
 *   llvm-ar  archives with `libtool -static`, the `crs OUT OBJS…` cc-rs calls.
 *
 * It runs in a build tree this machine shares, like scripts/gpui-build.mjs
 * (that script's header says why a shared tree: Cargo rebuilds only what
 * changed, whichever checkout ran it, and no worktree grows its own multi-GB
 * target). The tree is `windows/lattice` under the shared build root
 * (`$LATTICE_GPUI_BUILD_DIR`, scripts/lib/shared-build-root.mjs): this
 * checkout's files are mirrored into it (scripts/lib/mirror-tree.mjs) and
 * cargo-xwin builds in its gpui/, writing gpui/target there. The mirror,
 * manifest, shims and lock are this script's own, apart from the macOS build's,
 * so a Windows check and a GPUI release build run at the same time. Only one
 * Windows check writes the tree at once: the lock
 * (`/tmp/lattice-windows-clippy.lock`, scripts/lib/gpui-lock.mjs) is held from
 * the mirror to the end of clippy. Before this, each checkout built its own
 * about 4 GB `windows-target`. Warm, the whole workspace takes about 2.5
 * minutes. Cargo runs with the system's temp folder as TMPDIR, never the
 * build root's (scripts/lib/cargo-env.mjs).
 */
import { execFileSync, spawn, spawnSync } from "node:child_process";
import { chmodSync, mkdirSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { cargoEnv } from "./lib/cargo-env.mjs";
import { mirrorTree } from "./lib/mirror-tree.mjs";
import { sharedBuildRoot } from "./lib/shared-build-root.mjs";
import { isMain } from "./lib/util.mjs";

const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
export const TARGET = "x86_64-pc-windows-msvc";

/** Whether `cargo xwin` can run here at all, without downloading anything. */
export function cargoXwinInstalled() {
  // From the filesystem root: in the checkout, rust-toolchain.toml makes rustup
  // download the pinned toolchain before cargo answers (CI's test job has none).
  const probe = spawnSync("cargo", ["xwin", "--version"], { cwd: path.parse(repo).root, encoding: "utf8", env: { ...process.env, PATH: cargoPath() } });
  return probe.status === 0;
}

function cargoPath() {
  const home = process.env.HOME ?? "";
  return [`${home}/.cargo/bin`, process.env.PATH ?? ""].filter(Boolean).join(path.delimiter);
}

const SHIMS = {
  "llvm-rc": `#!/bin/bash
# Stand-in for llvm-rc: cargo check and clippy never link, so an empty .res
# is enough for embed-resource's invocation to succeed.
out=""
prev=""
for arg in "$@"; do
  case "$prev" in
    -fo|-fo=|/fo) out="$arg" ;;
  esac
  prev="$arg"
done
if [ -n "$out" ]; then : > "$out"; fi
exit 0
`,
  "llvm-ar": `#!/bin/bash
# Stand-in for llvm-ar over libtool: cc-rs calls \`llvm-ar crs OUT OBJS…\`.
op="$1"; shift
out=""; objs=()
for arg in "$@"; do
  case "$arg" in
    crs|rcs|csr|cq|qc|rs|rc|x) ;;
    *) if [ -z "$out" ]; then out="$arg"; else objs+=("$arg"); fi ;;
  esac
done
[ -n "$out" ] || exit 0
exec /usr/bin/libtool -static -o "$out" "\${objs[@]}"
`,
};

function writeShims(directory) {
  mkdirSync(directory, { recursive: true });
  for (const [name, body] of Object.entries(SHIMS)) {
    const file = path.join(directory, name);
    writeFileSync(file, body);
    chmodSync(file, 0o755);
  }
  return directory;
}

/**
 * Runs cargo without blocking the event loop, so a SIGTERM or Ctrl-C reaches
 * the lock module's handler at once, and stops cargo on the way out rather
 * than leaving it compiling in the shared tree after the lock is released.
 */
function runCargo(args, options) {
  return new Promise((resolve, reject) => {
    const child = spawn("cargo", args, { ...options, stdio: "inherit" });
    const stop = () => child.exitCode === null && child.kill("SIGTERM");
    process.on("exit", stop);
    child.on("error", reject);
    child.on("close", (code, signal) => {
      process.off("exit", stop);
      resolve(code ?? (signal ? 1 : 0));
    });
  });
}

async function main() {
  if (!cargoXwinInstalled()) {
    console.error("windows-clippy: cargo-xwin is not installed. Run `cargo install cargo-xwin`, or leave this stage out (`ci:local` skips it on its own).");
    process.exit(1);
  }
  // Loaded here: importing it installs signal handlers, which a caller that
  // only wants cargoXwinInstalled() (scripts/signoff.mjs) must not get.
  const { acquireWindowsLock, releaseWindowsLock } = await import("./lib/gpui-lock.mjs");
  const root = path.join(sharedBuildRoot(), "windows");
  const tree = path.join(root, "lattice");
  mkdirSync(tree, { recursive: true });

  await acquireWindowsLock(repo);
  try {
    const mirrored = Date.now();
    const files = execFileSync("git", ["ls-files", "-z", "--cached", "--others", "--exclude-standard"], { cwd: repo, encoding: "utf8", maxBuffer: 64 * 1024 * 1024 })
      .split("\0")
      .filter(Boolean);
    const { written, deleted } = mirrorTree(repo, tree, files, path.join(root, "manifest.json"));
    console.log(`windows-clippy: mirrored ${repo} into ${tree} (${written} written, ${deleted} deleted, ${((Date.now() - mirrored) / 1000).toFixed(0)} s)`);

    const shims = writeShims(path.join(root, "shims"));
    // The shared tree's own gpui/target, whatever this shell points Cargo at.
    const env = cargoEnv({ ...process.env, PATH: [shims, cargoPath()].join(path.delimiter), CARGO_BUILD_JOBS: process.env.CARGO_BUILD_JOBS ?? "4" });
    delete env.CARGO_TARGET_DIR;
    delete env.CARGO_BUILD_TARGET_DIR;
    const started = Date.now();
    console.log(`windows-clippy: ${TARGET} clippy -D warnings in ${path.join(tree, "gpui")}`);
    const status = await runCargo(["xwin", "clippy", "--target", TARGET, "--workspace", "--all-targets", "--locked", "--", "-D", "warnings"], { cwd: path.join(tree, "gpui"), env });
    console.log(`windows-clippy: ${status === 0 ? "finished" : "failed"} after ${((Date.now() - started) / 1000).toFixed(0)} s`);
    process.exitCode = status;
  } finally {
    releaseWindowsLock();
  }
}

if (isMain(import.meta.url)) {
  await main().catch((error) => {
    console.error(`windows-clippy: ${error.message}`);
    process.exit(1);
  });
}
