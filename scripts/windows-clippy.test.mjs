// @vitest-environment node
import { execFileSync, spawnSync } from "node:child_process";
import { chmodSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { TARGET } from "./windows-clippy.mjs";

const script = path.join(path.dirname(fileURLToPath(import.meta.url)), "windows-clippy.mjs");
let scratch;

beforeEach(() => {
  scratch = mkdtempSync(path.join(os.tmpdir(), "windows-clippy-"));
});

afterEach(() => {
  rmSync(scratch, { recursive: true, force: true });
});

/**
 * Runs the script under a build root, as `pnpm ci:local` runs it, with a
 * stand-in cargo in `$HOME/.cargo/bin` (the script puts that first on PATH)
 * that answers `cargo xwin --version` and records the clippy run's TMPDIR.
 */
function runUnderBuildRoot() {
  const home = path.join(scratch, "home");
  const bin = path.join(home, ".cargo", "bin");
  const root = path.join(scratch, "build-root");
  const record = path.join(scratch, "clippy-run.txt");
  mkdirSync(bin, { recursive: true });
  mkdirSync(path.join(root, "tmp"), { recursive: true });
  writeFileSync(
    path.join(bin, "cargo"),
    `#!/bin/sh
[ "$1 $2" = "xwin --version" ] && exit 0
printf 'TMPDIR=%s\\nARGS=%s\\n' "\${TMPDIR-<unset>}" "$*" > "${record}"
`,
  );
  chmodSync(path.join(bin, "cargo"), 0o755);
  const run = spawnSync(process.execPath, [script], {
    encoding: "utf8",
    env: { ...process.env, HOME: home, LATTICE_BUILD_ROOT: root, TMPDIR: path.join(root, "tmp"), LATTICE_WINDOWS_TARGET_DIR: "" },
  });
  const [tmpdir, args] = readFileSync(record, "utf8").trim().split("\n");
  return { run, root, tmpdir: tmpdir.slice("TMPDIR=".length), args: args.slice("ARGS=".length) };
}

describe.skipIf(process.platform === "win32")("windows-clippy.mjs", () => {
  it("runs cargo xwin clippy with the system's temp folder, not the build root's", () => {
    const { run, root, tmpdir, args } = runUnderBuildRoot();
    expect(run.status, run.stderr).toBe(0);
    expect(args).toBe(`xwin clippy --target ${TARGET} --workspace --all-targets --locked -- -D warnings`);
    expect(tmpdir.startsWith(root)).toBe(false);
    expect(tmpdir).toBe(process.platform === "darwin" ? execFileSync("getconf", ["DARWIN_USER_TEMP_DIR"], { encoding: "utf8" }).trim() : "<unset>");
  });
});
