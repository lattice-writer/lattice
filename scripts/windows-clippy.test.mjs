// Intent: the captain's ask (LATT-199, part shared-windows-tree) that Windows
// clippy build in one tree this machine shares, under a lock of its own,
// instead of a windows-target in every task's checkout.
// @vitest-environment node
import { execFileSync, spawnSync } from "node:child_process";
import { chmodSync, cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { TARGET } from "./windows-clippy.mjs";

const scripts = path.dirname(fileURLToPath(import.meta.url));
let scratch;

beforeEach(() => {
  // Real path: the script runs only when Node's resolved main module is the
  // one it was asked for, and macOS's temp folder is behind a symlink.
  scratch = realpathSync(mkdtempSync(path.join(os.tmpdir(), "windows-clippy-")));
});

afterEach(() => {
  rmSync(scratch, { recursive: true, force: true });
});

/**
 * A checkout of its own (the script mirrors the repository it sits in, which
 * must not be this one: that is thousands of files) holding the script, its
 * helpers and one GPUI source file, with a stand-in cargo in `$HOME/.cargo/bin`
 * (the script puts that first on PATH) that answers `cargo xwin --version` and
 * records the clippy run's directory, TMPDIR and target dir.
 */
function fixture() {
  const checkout = path.join(scratch, "checkout");
  mkdirSync(path.join(checkout, "scripts", "lib"), { recursive: true });
  mkdirSync(path.join(checkout, "gpui"), { recursive: true });
  for (const file of ["windows-clippy.mjs", "lib/cargo-env.mjs", "lib/mirror-tree.mjs", "lib/shared-build-root.mjs", "lib/util.mjs", "lib/gpui-lock.mjs"]) {
    cpSync(path.join(scripts, file), path.join(checkout, "scripts", file));
  }
  writeFileSync(path.join(checkout, "gpui", "lib.rs"), "// source\n");
  execFileSync("git", ["init", "-q"], { cwd: checkout });
  execFileSync("git", ["add", "-A"], { cwd: checkout });

  const home = path.join(scratch, "home");
  const bin = path.join(home, ".cargo", "bin");
  const record = path.join(scratch, "clippy-run.txt");
  const probe = path.join(scratch, "probe-dir.txt");
  mkdirSync(bin, { recursive: true });
  writeFileSync(
    path.join(bin, "cargo"),
    `#!/bin/sh
[ "$1 $2" = "xwin --version" ] && pwd -P > "${probe}" && exit 0
printf 'CWD=%s\\nTMPDIR=%s\\nTARGET=%s\\nSOURCE=%s\\nARGS=%s\\n' "$(pwd -P)" "\${TMPDIR-<unset>}" "\${CARGO_TARGET_DIR-<unset>}" "$(cat lib.rs)" "$*" > "${record}"
`,
  );
  chmodSync(path.join(bin, "cargo"), 0o755);

  const shared = path.join(scratch, "shared");
  const run = () =>
    spawnSync(process.execPath, [path.join(checkout, "scripts", "windows-clippy.mjs")], {
      cwd: checkout,
      encoding: "utf8",
      env: {
        ...process.env,
        HOME: home,
        LATTICE_GPUI_BUILD_DIR: shared,
        LATTICE_WINDOWS_CLIPPY_LOCK_DIR: path.join(scratch, "windows.lock"),
        LATTICE_BUILD_ROOT: path.join(scratch, "build-root"),
        TMPDIR: path.join(scratch, "build-root", "tmp"),
        CARGO_TARGET_DIR: path.join(scratch, "stray-target"),
      },
    });
  const recorded = () => Object.fromEntries(readFileSync(record, "utf8").trim().split("\n").map((line) => [line.slice(0, line.indexOf("=")), line.slice(line.indexOf("=") + 1)]));
  return { checkout, shared, run, recorded, probedIn: () => readFileSync(probe, "utf8").trim() };
}

describe.skipIf(process.platform === "win32")("windows-clippy.mjs", () => {
  it("lints a mirror in the machine's shared Windows tree, not a build tree in the checkout", () => {
    const { checkout, shared, run, recorded } = fixture();
    const result = run();
    expect(result.status, result.stderr).toBe(0);
    const seen = recorded();
    expect(seen.ARGS).toBe(`xwin clippy --target ${TARGET} --workspace --all-targets --locked -- -D warnings`);
    expect(seen.CWD).toBe(path.join(shared, "windows", "lattice", "gpui"));
    expect(seen.SOURCE).toBe("// source");
    expect(seen.TARGET).toBe("<unset>");
    expect(existsSync(path.join(checkout, ".tmp"))).toBe(false);
    expect(existsSync(path.join(scratch, "stray-target"))).toBe(false);
  });

  it("asks for cargo-xwin outside the checkout, whose pinned toolchain rustup would download first", () => {
    const { run, probedIn } = fixture();
    expect(run().status).toBe(0);
    expect(probedIn()).toBe(path.parse(scratch).root);
  });

  it("runs cargo with the system's temp folder, not the build root's", () => {
    const { run, recorded } = fixture();
    expect(run().status).toBe(0);
    const tmpdir = recorded().TMPDIR;
    expect(tmpdir.startsWith(path.join(scratch, "build-root"))).toBe(false);
    expect(tmpdir).toBe(process.platform === "darwin" ? execFileSync("getconf", ["DARWIN_USER_TEMP_DIR"], { encoding: "utf8" }).trim() : "<unset>");
  });

  it("mirrors an edit made between two runs into the tree, and releases its lock", () => {
    const { checkout, run, recorded } = fixture();
    expect(run().status).toBe(0);
    writeFileSync(path.join(checkout, "gpui", "lib.rs"), "// edited\n");
    expect(run().status).toBe(0);
    expect(recorded().SOURCE).toBe("// edited");
    expect(existsSync(path.join(scratch, "windows.lock"))).toBe(false);
  });
});
