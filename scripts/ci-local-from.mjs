/**
 * The two ends of the handover between Macs for `pnpm ci:local`: what a
 * passing `--headless` leaves, and what `--windowed --from` does with it
 * (the rule is scripts/lib/ci-local-handover.mjs; docs/agent-validation.md,
 * "Two computers").
 */
import { execFileSync } from "node:child_process";
import path from "node:path";
import { outputPaths } from "./lib/build-root.mjs";
import { fileDigest, writeRecord } from "./lib/ci-local-headless.mjs";
import { handoverAllowed, handoverDigests, installHandover, readHandover, toolchain, writeHandover } from "./lib/ci-local-handover.mjs";

const git = (repo, ...args) => execFileSync("git", args, { cwd: repo, encoding: "utf8" }).trim();

/** Writes the handover folder for a tree, under the build root; returns its path. */
export async function leaveHandover({ repo, tree, head, trailer, stages, binaryDir }) {
  // The pass is already recorded; a folder that cannot be written (a full disk) must not turn it into a failure.
  try {
    return await writeHandover({
      dir: path.join(outputPaths(repo).handover, tree),
      from: binaryDir,
      record: { tree: git(repo, "rev-parse", "HEAD^{tree}"), head, trailer, stages: stages.map((stage) => ({ name: stage.name, state: stage.skip ? "skipped" : "passed" })), ...toolchain(repo), recordedAt: new Date().toISOString() },
    });
  } catch (error) {
    return `none (could not write it: ${error.message})`;
  }
}

/**
 * Checks the folder against this checkout, then, unless this is only a plan,
 * installs its binaries into gpui/target/release, points the app at this
 * checkout's PDFium and island pages, and keeps the record on this Mac where
 * the ordinary windowed check reads it. The record is written only after the
 * digests of the installed files matched, so a refused folder leaves nothing
 * behind.
 */
export async function takeHandover({ repo, binary, dir, start, trailer, all, left, plan }) {
  if (!left) return {};
  const record = readHandover(dir);
  const needsBinary = all.some((stage) => stage.name === "gpui-e2e" && !stage.skip);
  let local;
  try {
    local = { tree: git(repo, "rev-parse", "HEAD^{tree}"), clean: start.clean, trailer, ...toolchain(repo) };
  } catch (error) {
    return { refusal: `cannot read this Mac's rustc: ${error.message}` };
  }
  const check = handoverAllowed({ record, local, digests: await handoverDigests(dir), needsBinary });
  if (!check.ok) return { refusal: check.reason };
  if (plan) return { accepted: true };
  if (needsBinary) await installHandover({ dir, record, dest: path.dirname(binary) });
  writeRecord({ tree: start.tree, head: git(repo, "rev-parse", "HEAD"), trailer, binary: await fileDigest(binary), from: path.basename(dir), recordedAt: new Date().toISOString() });
  // The binary was built where its source tree lived, and PDFium is looked
  // for there last: name this checkout's. The island pages are built here by
  // gpui/script/e2e; the variable pins them whatever the binary's real path.
  const platform = { "arm64-darwin": "mac-arm64", "x64-darwin": "mac-x64" }[`${process.arch}-${process.platform}`];
  if (platform) process.env.PDFIUM_LIBRARY_PATH = path.join(repo, "gpui", "vendor", "pdfium", platform, "lib");
  process.env.LATTICE_GPUI_ISLANDS_DIR = path.join(repo, "gpui", "islands", "dist");
  return {};
}

/** What the windowed step needs here before the e2e: the packages the island pages build from, and this checkout's PDFium. */
export function fromStages(repo, all) {
  return [
    ...all.filter((stage) => stage.name === "install"),
    { name: "pdfium", why: "PDFium for this checkout (checksum-verified; skipped when present)", command: path.join(repo, "gpui", "script", "fetch-pdfium"), args: [], timeout: 300_000 },
  ];
}
