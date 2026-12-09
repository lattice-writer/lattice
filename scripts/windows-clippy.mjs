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
 * The build tree is `LATTICE_WINDOWS_TARGET_DIR`, else
 * `$LATTICE_BUILD_ROOT/windows-target`, else `.tmp/windows-target` in this
 * checkout (about 4 GB; scripts/lib/build-root.mjs). It is never the macOS
 * build's target dir. Warm, the whole workspace takes about 2.5 minutes.
 * Cargo runs with the system's temp folder as TMPDIR, never the build root's
 * (scripts/lib/cargo-env.mjs).
 */
import { spawnSync } from "node:child_process";
import { chmodSync, mkdirSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { outputPaths } from "./lib/build-root.mjs";
import { cargoEnv } from "./lib/cargo-env.mjs";
import { isMain } from "./lib/util.mjs";

const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
export const TARGET = "x86_64-pc-windows-msvc";

/** Whether `cargo xwin` can run here at all, without downloading anything. */
export function cargoXwinInstalled() {
  const probe = spawnSync("cargo", ["xwin", "--version"], { encoding: "utf8", env: { ...process.env, PATH: cargoPath() } });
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

if (isMain(import.meta.url)) {
  if (!cargoXwinInstalled()) {
    console.error("windows-clippy: cargo-xwin is not installed. Run `cargo install cargo-xwin`, or leave this stage out (`ci:local` skips it on its own).");
    process.exit(1);
  }
  const { tmp, windowsTarget: targetDir } = outputPaths(repo);
  const shims = writeShims(path.join(tmp, "windows-clippy-shims"));
  console.log(`windows-clippy: ${TARGET} clippy -D warnings, build tree ${targetDir}`);
  const run = spawnSync(
    "cargo",
    ["xwin", "clippy", "--target", TARGET, "--workspace", "--all-targets", "--locked", "--", "-D", "warnings"],
    {
      cwd: path.join(repo, "gpui"),
      stdio: "inherit",
      env: cargoEnv({
        ...process.env,
        PATH: [shims, cargoPath()].join(path.delimiter),
        CARGO_TARGET_DIR: targetDir,
        CARGO_BUILD_JOBS: process.env.CARGO_BUILD_JOBS ?? "4",
      }),
    },
  );
  process.exit(run.status ?? 1);
}
