/**
 * The record `pnpm ci:local --headless` keeps when every headless stage passes
 * on a clean commit, which `pnpm ci:local --windowed` reads before it opens a
 * window (docs/agent-validation.md). One file per tree, in the machine-wide
 * GPUI build directory: the two steps may run in different sessions, and a
 * tree names the content that passed, whatever commit carries it.
 *
 * It also holds the digest of the GPUI binary the headless build copied back,
 * because the windowed step runs that file and compiles nothing: a binary some
 * other build replaced since is not the one the record vouches for.
 */
import { createHash } from "node:crypto";
import { createReadStream, existsSync, mkdirSync, readFileSync, renameSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";

export function headlessDir(env = process.env) {
  const root = env.LATTICE_GPUI_BUILD_DIR || (process.platform === "darwin" ? path.join(os.homedir(), "Library", "Caches", "lattice-gpui-build") : path.join(os.homedir(), ".cache", "lattice-gpui-build"));
  return path.join(root, "ci-local-headless");
}

export function recordFile(tree, env = process.env) {
  return path.join(headlessDir(env), `${tree}.json`);
}

/** The SHA-256 of a file, or null when there is none. */
export function fileDigest(file) {
  if (!existsSync(file)) return Promise.resolve(null);
  return new Promise((resolve, reject) => {
    const hash = createHash("sha256");
    createReadStream(file)
      .on("data", (chunk) => hash.update(chunk))
      .on("error", reject)
      .on("end", () => resolve(hash.digest("hex")));
  });
}

/** Writes the record through a rename, so a reader never sees half a file. */
export function writeRecord(record, env = process.env) {
  const file = recordFile(record.tree, env);
  mkdirSync(path.dirname(file), { recursive: true });
  const partial = `${file}.${process.pid}`;
  writeFileSync(partial, `${JSON.stringify(record, null, 2)}\n`);
  renameSync(partial, file);
  return file;
}

export function readRecord(tree, env = process.env) {
  try {
    return JSON.parse(readFileSync(recordFile(tree, env), "utf8"));
  } catch {
    return null;
  }
}

/**
 * Whether the windowed step may run: the record for this tree exists, was made
 * for the same trailer (the same stages and e2e modules, so `--full` in one
 * step and not the other is refused), and the binary on disk is the one the
 * headless build left. `binary` is the digest of gpui/target/release/lattice-gpui
 * now, or null when it is missing; a record without one needed none.
 */
export function windowedAllowed({ record, tree, trailer, binary, needsBinary }) {
  if (!record) return { ok: false, reason: `no headless pass is recorded for tree ${tree}; run pnpm ci:local --headless on this commit first` };
  if (record.trailer !== trailer) return { ok: false, reason: `the headless pass recorded "${record.trailer}", not "${trailer}"; run both steps with the same options` };
  if (needsBinary && !binary) return { ok: false, reason: "gpui/target/release/lattice-gpui is missing; the windowed step compiles nothing, so run pnpm ci:local --headless in this checkout again" };
  if (needsBinary && record.binary !== binary) return { ok: false, reason: "gpui/target/release/lattice-gpui is not the binary the headless pass built (another build replaced it); run pnpm ci:local --headless in this checkout again" };
  return { ok: true };
}
