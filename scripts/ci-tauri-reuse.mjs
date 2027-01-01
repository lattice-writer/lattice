#!/usr/bin/env node
/**
 * When a push to main may leave out `cargo test` and `cargo clippy` for the
 * Tauri crates. Every push to main runs ci.yml's rust, rust-linux and
 * rust-windows jobs to keep their dependency caches, so a run of editor-only
 * merges tests and lints the same Rust inputs again each time. Both steps are
 * left out only when all of this holds, and anything unknown runs them:
 *
 *   1. Since the last commit on main's first-parent history that changes
 *      anything else (the base), every commit changes only src/editor/ .ts and
 *      .tsx files or docs/visual-editor-spec.md (reuseBase, asked by
 *      ci-tier.mjs through tauriTier, never for a full run).
 *   2. No Rust input is among them: nothing a src-tauri source compiles in, and
 *      no source whose inputs cannot be read off its text (reuseBase).
 *   3. In a push run of the base on main, the same platform's job ran both
 *      steps and both passed. A skipped step is not a pass, so a base that
 *      itself reused an older result proves nothing (proof).
 *   4. The job restored its dependency cache by its exact key; otherwise the
 *      steps run and what they build is saved.
 *
 * `node scripts/ci-tauri-reuse.mjs <job>` is the step each of those jobs runs
 * after restoring its cache: it writes `skip` to $GITHUB_OUTPUT and says why.
 * A re-run attempt is someone asking for the checks, so it runs them.
 */
import { execFileSync } from "node:child_process";
import { appendFileSync, readFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { rustIncludes } from "./gate-changed.mjs";
import { isMain } from "./lib/util.mjs";

const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

const EDITOR_ONLY = /^(src\/editor\/.+\.tsx?|docs\/visual-editor-spec\.md)$/;
/** How far back a base is looked for; a longer run of editor merges is checked again. */
const DEPTH = 200;

/** HEAD's first-parent history, newest first, each commit with its parents and what it changes against the first. */
export function mainHistory(cwd = repo) {
  const out = execFileSync("git", ["-c", "core.quotePath=false", "log", "--first-parent", "--diff-merges=first-parent", "--no-renames", "--name-only", "--format=%x01%H %P", "-n", String(DEPTH), "HEAD"], { cwd, encoding: "utf8", maxBuffer: 64 * 1024 * 1024 });
  return out
    .split("\x01")
    .filter(Boolean)
    .map((block) => {
      const [head, ...files] = block.split("\n").filter(Boolean);
      const [sha, ...parents] = head.split(" ").filter(Boolean);
      return { sha, parents, files };
    });
}

/**
 * Why the Rust inputs cannot be read off these sources ([file, text]), or null.
 * An `include!` whose path is built (`env!`, a macro) could name any file, and
 * so could code that names the editor's files to read them when a test runs.
 */
function unreadableInput(sources) {
  for (const [file, text] of sources) {
    const code = text.replace(/^\s*\/\/.*$/gm, "");
    if (/\binclude(?:_str|_bytes)?!\s*[([{](?!\s*(?:concat!\s*\(\s*)?")/.test(code)) return `${file} includes a path that cannot be read from its source`;
    if (/src\/editor|visual-editor-spec/.test(code)) return `${file} names an editor file`;
  }
  return null;
}

function rustSources(cwd = repo) {
  const files = execFileSync("git", ["ls-files", "-z", "src-tauri/*.rs"], { cwd, encoding: "utf8" }).split("\0").filter(Boolean);
  return files.map((file) => [file, readFileSync(path.join(cwd, file), "utf8")]);
}

/**
 * The base for conditions 1 and 2, as `{ base, reason }`: `base` is "" when the
 * checks have to run. `scan` carries what the git and source scans find; tests
 * pass their own.
 */
export function reuseBase(scan = null) {
  const full = (reason) => ({ base: "", reason });
  try {
    const { history, sources, includes } = scan ?? { history: mainHistory(), sources: rustSources(), includes: rustIncludes() };
    const unreadable = unreadableInput(sources);
    if (unreadable) return full(unreadable);
    for (const [at, { sha, parents, files }] of history.entries()) {
      // A shallow clone's last commit lists its whole tree as added.
      if (!parents.length) return full(`the history before ${sha.slice(0, 9)} is missing`);
      const other = files.find((file) => !EDITOR_ONLY.test(file));
      if (other) {
        return at === 0 ? full(`this commit changes ${other}`) : { base: sha, reason: `only editor files changed in the ${at} commit(s) since ${sha.slice(0, 9)}` };
      }
      const input = files.find((file) => includes.some(({ target, prefix }) => (prefix ? file.startsWith(target) : file === target)));
      if (input) return full(`a Tauri source compiles in ${input}`);
    }
    return full(`no commit with other changes in the last ${history.length}`);
  } catch (error) {
    return full(`the comparison failed (${error.message.split("\n")[0]})`);
  }
}

/** What ci-tier.mjs says and hands the Rust jobs; only a push to main that is not a full run (`full` says why) has a base. */
export function tauriTier({ mainPush = false, full = "" } = {}) {
  const { base, reason } = !mainPush ? { base: "", reason: "" } : full ? { base: "", reason: `every job runs: ${full}` } : reuseBase();
  const line = base ? `Tauri cargo test and clippy: a platform may skip them, ${reason}; each Rust job says what it did.` : `Tauri cargo test and clippy run: ${reason}.`;
  return { lines: mainPush ? ["", line] : [], outputs: { "tauri-base": base, "tauri-reason": reason } };
}

// The names GitHub gives the two unnamed `run:` steps. Naming them in ci.yml
// would end the match with every earlier run (ci-tauri-reuse.test.mjs).
const STEPS = ["Run cargo test ", "Run cargo clippy "];

/**
 * Condition 3: the id of a push run of `base` on main whose `job` ran both
 * steps and passed them, or null. `get` reads a repository API path.
 */
async function proof({ base, job, get }) {
  const { workflow_runs: runs } = await get(`actions/workflows/ci.yml/runs?head_sha=${base}&event=push&branch=main&per_page=100`);
  for (const run of runs) {
    // Every attempt: a re-run of one failed job leaves the others' passes in the first.
    const { jobs } = await get(`actions/runs/${run.id}/jobs?filter=all&per_page=100`);
    const passed = jobs.some((candidate) => candidate.name === job && STEPS.every((step) => candidate.steps?.some(({ name, conclusion }) => name.startsWith(step) && conclusion === "success")));
    if (passed) return run.id;
  }
  return null;
}

async function githubApi(route) {
  const url = `${process.env.GITHUB_API_URL || "https://api.github.com"}/repos/${process.env.GITHUB_REPOSITORY}/${route}`;
  const response = await fetch(url, { headers: { authorization: `Bearer ${process.env.GH_TOKEN}`, accept: "application/vnd.github+json" }, signal: AbortSignal.timeout(30_000) });
  if (!response.ok) throw new Error(`GitHub answered ${response.status} for ${route}`);
  return response.json();
}

/** All four conditions for one job, as `{ skip, why }`. */
export async function decide({ job, base, baseReason, cacheHit, attempt, get = githubApi }) {
  const run = (why) => ({ skip: false, why });
  if (!base) return run(baseReason || "the change selection gave no base");
  if (attempt !== "1") return run("this is a re-run");
  if (cacheHit !== "true") return run("the dependency cache was not restored by its exact key");
  try {
    const passed = await proof({ base, job, get });
    if (!passed) return run(`no run of ${base.slice(0, 9)} on main has passed both steps in ${job}`);
    return { skip: true, why: `${baseReason}, ${job} passed both steps there (run ${passed}), and its dependency cache is complete` };
  } catch (error) {
    return run(`the earlier result could not be read (${error.message.split("\n")[0]})`);
  }
}

async function main() {
  const { TAURI_BASE: base, TAURI_BASE_REASON: baseReason, CACHE_HIT: cacheHit, GITHUB_RUN_ATTEMPT: attempt, GITHUB_OUTPUT, GITHUB_STEP_SUMMARY } = process.env;
  const { skip, why } = await decide({ job: process.argv[2], base, baseReason, cacheHit, attempt });
  const line = `Tauri cargo test and clippy ${skip ? "skipped" : "run"}: ${why}.`;
  console.log(line);
  if (GITHUB_STEP_SUMMARY) appendFileSync(GITHUB_STEP_SUMMARY, `${line}\n`);
  if (GITHUB_OUTPUT) appendFileSync(GITHUB_OUTPUT, `skip=${skip}\n`);
}

if (isMain(import.meta.url)) await main();
