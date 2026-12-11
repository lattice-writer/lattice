/**
 * The handover folder a passing `pnpm ci:local --headless` leaves for another
 * Mac, and the rule by which `pnpm ci:local --windowed --from <folder>` accepts
 * it (docs/agent-validation.md, "Two computers").
 *
 * The background step runs on a Mac someone sits at (it compiles and tests,
 * opens no window); the windowed step runs on the Mac mini, which may open
 * windows. The folder carries what the second Mac would otherwise rebuild:
 *
 *   record.json        what passed: the commit's tree, the CI-local trailer,
 *                      each stage, the SHA-256 of the three binaries, `rustc -V` and
 *                      the target triple they were built for
 *   bin/lattice-gpui   the offscreen-shots release binaries, all three that
 *   bin/lattice-typst  the e2e runs from beside the app
 *   bin/lattice-mcp-bridge
 *
 * The windowed step runs a binary it did not build, so it takes the folder
 * only for the same content and the same build: every field below must match,
 * and the digests are read from the files being installed, not from the
 * record alone.
 */
import { execFileSync } from "node:child_process";
import { chmodSync, copyFileSync, existsSync, mkdirSync, readFileSync, readdirSync, renameSync, rmSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileDigest } from "./ci-local-headless.mjs";

const HANDOVER_VERSION = 1;
/** The record's digest field of each binary; the e2e runs all three (lattice-mcp-bridge in its mcp_projects module). */
const KEYS = { "lattice-gpui": "gpui", "lattice-typst": "typst", "lattice-mcp-bridge": "bridge" };
export const BINARIES = Object.keys(KEYS);
const HEX64 = /^[0-9a-f]{64}$/;
const HEX40 = /^[0-9a-f]{40}$/;

/** `rustc -V` and the host triple of the toolchain gpui/ builds with (gpui/rust-toolchain.toml pins it apart from the root's). */
export function toolchain(repo) {
  const run = (...args) => execFileSync("rustc", args, { cwd: path.join(repo, "gpui"), encoding: "utf8" });
  const verbose = run("-vV");
  const triple = /^host: (\S+)$/m.exec(verbose)?.[1];
  if (!triple) throw new Error("rustc -vV names no host triple");
  return { rustc: run("-V").trim(), triple };
}

export const handoverRecordFile = (dir) => path.join(dir, "record.json");
const handoverBinary = (dir, name) => path.join(dir, "bin", name);

export function readHandover(dir) {
  try {
    return JSON.parse(readFileSync(handoverRecordFile(dir), "utf8"));
  } catch {
    return null;
  }
}

/** Whether a record read from disk has the shape this version writes. */
function wellFormed(record) {
  return (
    record !== null &&
    typeof record === "object" &&
    record.version === HANDOVER_VERSION &&
    HEX40.test(record.tree ?? "") &&
    typeof record.trailer === "string" &&
    typeof record.rustc === "string" &&
    typeof record.triple === "string" &&
    Array.isArray(record.stages) &&
    (record.gpui === null || HEX64.test(record.gpui ?? "")) &&
    (record.typst === null || HEX64.test(record.typst ?? "")) &&
    (record.bridge === null || HEX64.test(record.bridge ?? ""))
  );
}

/**
 * Whether the windowed step may take this folder. `local` is this checkout
 * now: its tree (40 hex), whether its working tree is clean, the trailer this
 * run would print, and the toolchain here. `digests` are those of the files in
 * the folder. `needsBinary` is whether a stage will run the GPUI binary.
 * Every refusal names its `field`; the first failing check wins.
 */
export function handoverAllowed({ record, local, digests, needsBinary }) {
  const refuse = (field, reason) => ({ ok: false, field, reason });
  if (!wellFormed(record)) return refuse("record", "the folder holds no readable record.json of this version; run pnpm ci:local --headless on the other Mac again");
  if (record.tree !== local.tree) return refuse("tree", `the folder is for tree ${record.tree.slice(0, 12)}, this checkout is at ${local.tree.slice(0, 12)}; check out the same commit`);
  if (!local.clean) return refuse("clean", "the working tree has uncommitted changes; the folder names a commit's tree");
  if (record.trailer !== local.trailer) return refuse("trailer", `the folder recorded "${record.trailer}", this run would print "${local.trailer}"; run both steps with the same options`);
  if (record.rustc !== local.rustc) return refuse("rustc", `the binaries were built by ${record.rustc}, this Mac has ${local.rustc}`);
  if (record.triple !== local.triple) return refuse("triple", `the binaries were built for ${record.triple}, this Mac is ${local.triple}`);
  if (needsBinary) {
    for (const name of BINARIES) {
      const key = KEYS[name];
      if (!record[key]) return refuse(key, `the record names no digest for ${name}`);
      if (!digests[key]) return refuse(key, `bin/${name} is missing from the folder`);
      if (record[key] !== digests[key]) return refuse(key, `bin/${name} is not the file the record vouches for (its digest differs)`);
    }
  }
  return { ok: true };
}

/**
 * Writes the folder: the binaries, then record.json last, through a rename of
 * the whole folder so a reader never sees half of one. Digests are taken from
 * the copies. A missing binary is recorded as null.
 */
export async function writeHandover({ dir, record, from }) {
  const staging = `${dir}.${process.pid}`;
  try {
    rmSync(staging, { recursive: true, force: true });
    mkdirSync(path.join(staging, "bin"), { recursive: true });
    const digests = {};
    for (const name of BINARIES) {
      const source = path.join(from, name);
      const key = KEYS[name];
      if (existsSync(source)) copyFileSync(source, handoverBinary(staging, name));
      digests[key] = await fileDigest(handoverBinary(staging, name));
    }
    writeFileSync(handoverRecordFile(staging), `${JSON.stringify({ version: HANDOVER_VERSION, ...record, ...digests }, null, 2)}\n`);
    rmSync(dir, { recursive: true, force: true });
    renameSync(staging, dir);
  } catch (error) {
    // A full disk is the usual failure, and the partial copy is what fills it.
    rmSync(staging, { recursive: true, force: true });
    throw error;
  }
  // Each folder holds about 250 MB and a checkout moves on to a new tree with
  // every commit, so only the newest stays, and a staging folder an earlier
  // killed run left (<tree>.<pid>) goes too.
  const parent = path.dirname(dir);
  for (const entry of readdirSync(parent)) if (/^[0-9a-f]{12}(\.\d+)?$/.test(entry) && path.join(parent, entry) !== dir) rmSync(path.join(parent, entry), { recursive: true, force: true });
  return dir;
}

/** The digests of the folder's binaries, null for a missing one. */
export async function handoverDigests(dir) {
  return Object.fromEntries(await Promise.all(BINARIES.map(async (name) => [KEYS[name], await fileDigest(handoverBinary(dir, name))])));
}

/**
 * Copies the folder's binaries into `dest` (gpui/target/release) through a
 * temporary name, and checks the digest of each copy, so the file that runs is
 * the one that was vouched for even if the folder changed after the check.
 */
export async function installHandover({ dir, record, dest }) {
  mkdirSync(dest, { recursive: true });
  for (const name of BINARIES) {
    const key = KEYS[name];
    const target = path.join(dest, name);
    const temporary = `${target}.handover-tmp`;
    copyFileSync(handoverBinary(dir, name), temporary);
    if ((await fileDigest(temporary)) !== record[key]) {
      rmSync(temporary, { force: true });
      throw new Error(`${name} changed while being installed; its digest no longer matches the record`);
    }
    chmodSync(temporary, 0o755);
    renameSync(temporary, target);
  }
}
