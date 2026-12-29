#!/usr/bin/env node
/**
 * `pnpm gate:changed`: the local check before pushing a change to src/
 * (docs/agent-validation.md). CI stays the full suite; this runs the stages
 * whose failures a change most often sends to CI, scoped to what the branch
 * changed against `origin/main`:
 *
 *   lint       oxlint over src and tools with the warning cap, as `pnpm lint`
 *              runs it: a new warning anywhere breaks the cap
 *   knip       unused files, exports and dependencies, always: a moved or
 *              deleted import strands a file anywhere in the tree
 *   typecheck  tsc over the app, the Node config and the island pages, as `pnpm build`
 *              runs it
 *   i18n       `pnpm i18n:check`, when a source or catalog changed
 *   perf       `pnpm perf:evidence`, when docs/performance* changed
 *   notices    `pnpm notices:check`, when a lockfile, manifest or the notices
 *              themselves changed
 *   rustfmt    `cargo fmt --check` over the Tauri crates, when a .rs file
 *              under src-tauri/ changed; it builds nothing
 *   gpui-fmt   `gpui/script/fmt --check` over the GPUI workspace and its e2e
 *              modules, when a .rs file under gpui/ (or the toolchain or
 *              script that formats them) changed; it builds nothing either
 *   vitest     the tests within two imports of the changed sources (their own
 *              tests and their importers', scripts/lib/import-graph.mjs; the
 *              suites further out, those that mount the whole app among them,
 *              run in the nightly, scripts/gpui-nightly.mjs), the tests
 *              `vitest related` finds from any other changed file, plus
 *              every test in src/platform/invariant-tests.json, which read
 *              stylesheets and fixtures, or run scripts, no import graph leads
 *              to (the React Compiler guard among them)
 *   shallow    those tests that are under scripts/ again, in a one-commit
 *              copy with no origin/main, as CI's test job checks out a tag
 *              (scripts/shallow-tests.mjs)
 *
 * Without it, agents assembled their own lists of test files, took 9–20
 * minutes a run, and still missed both real CI failures of a round: each was
 * an invariant test reading a stylesheet the change had edited.
 *
 * Every stage runs, so one pass shows every red. Each prints one line, and a
 * failed one prints a bounded excerpt of its log, which is kept whole under
 * .tmp/gate-changed/ (under LATTICE_BUILD_ROOT/tmp when that is set). A stage that outlives its timeout is killed and fails.
 * Nothing here opens a browser or builds Rust. When a change reaches the Rust
 * crate — src-tauri/, or a file elsewhere that Rust `include_str!`s — it says
 * so; `pnpm signoff` (scripts/signoff.mjs) runs these same stages and adds the
 * bundle budget, the Rust crates and the GPUI app, then records the result on
 * the pull request.
 *
 * Options:
 *   --base REF   compare against REF instead of origin/main (its merge base)
 */
import { spawn, execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { outputPaths } from "./lib/build-root.mjs";
import { importers, nearTests } from "./lib/import-graph.mjs";
import { invariantTests } from "./test-invariants.mjs";

const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
// .tmp/gate-changed, or under LATTICE_BUILD_ROOT (scripts/lib/build-root.mjs).
const logDir = path.join(outputPaths(repo).tmp, "gate-changed");

function parseArgs(argv) {
  const options = { base: "origin/main" };
  for (let index = 0; index < argv.length; index += 1) {
    if (argv[index] === "--base") options.base = argv[++index];
    else throw new Error(`Unknown option ${argv[index]}`);
  }
  return options;
}

const git = (...args) => execFileSync("git", args, { cwd: repo, encoding: "utf8" });

/**
 * Files the branch adds or modifies against the merge base, committed or not,
 * plus untracked ones. A deleted file has nothing to check by itself; the
 * tests that imported it fail in `vitest related` through their own edits, or
 * in CI.
 */
export function changedFiles(base) {
  const mergeBase = git("merge-base", "HEAD", base).trim();
  const lines = [
    ...git("-c", "core.quotePath=false", "diff", "--name-only", "--no-renames", mergeBase).split("\n"),
    ...git("-c", "core.quotePath=false", "ls-files", "--others", "--exclude-standard").split("\n"),
  ];
  return { mergeBase, files: [...new Set(lines.filter(Boolean))].filter((file) => existsSync(path.join(repo, file))) };
}

// What the GPUI host error catalog is written from, and the file it is.
const HOST_ERROR_INPUTS = /^(src\/platform\/host-errors?-[a-z-]+\.ts|scripts\/gpui-host-errors\.mjs|gpui\/crates\/lattice-gpui\/src\/host_errors\/catalog\.rs)$/;
// What the GPUI app's own translation catalogs are held to
// (`scripts/gpui-catalog.mjs --check`): the files themselves and the Lingui
// catalog whose translations they must not repeat.
const GPUI_CATALOG_INPUTS = /^(gpui\/crates\/lattice-i18n\/locales\/.*\.po|src\/locales\/zh-CN\/messages\.po|scripts\/gpui-catalog\.mjs|scripts\/lib\/po-blocks\.mjs)$/;
// What the GPUI animated icons are written from, and the file they are.
const ANIMATED_ICON_INPUTS = /^(src\/animated-icons\/.*|src\/styles\/app-shell\.css|scripts\/gpui-animated-icons\.mjs|gpui\/crates\/lattice-ui\/src\/animated_icon\/catalog\.rs)$/;
// What the GPUI symbol palette's glyph table is written from (the
// vocabulary's maths commands, set by the KaTeX the manifest and lockfile
// pin), and the file it is.
const SYMBOL_GLYPH_INPUTS = /^(package\.json|pnpm-lock\.yaml|scripts\/gpui-symbol-glyphs\.mjs|gpui\/crates\/lattice-editor\/src\/latex\/(vocabulary|symbol_glyphs)\.rs)$/;
// The inputs mise.toml's `notices` task lists: the closures are read from the
// installed trees, so the lockfiles and manifests are what moves them.
const NOTICE_INPUTS = /^(package\.json|pnpm-lock\.yaml|src-tauri\/(lattice-core\/)?Cargo\.(toml|lock)|scripts\/generate-notices\.mjs|scripts\/lib\/(util|package-notices|license-classification|license-grouping|dependency-closures|upstream-licenses)\.mjs|(public\/licenses|third_party\/upstream-licenses)\/.*|THIRD_PARTY_NOTICES\.md)$/;
const PERF_EVIDENCE_INPUTS = /^(docs\/performance(\.md|-data\/.*)|scripts\/check-perf-evidence\.mjs)$/;
// What `gpui/script/fmt --check` reads: the GPUI workspace's Rust, the
// toolchain whose rustfmt formats it, and the script itself. gpui/ is a Cargo
// workspace of its own that the Tauri crates' `cargo fmt` never reaches, and
// `pnpm ci:local` and gpui.yml fail on an unformatted line there.
const GPUI_FMT_INPUTS = /^gpui\/(.*\.rs|rust-toolchain\.toml|script\/fmt)$/;

/** signoff.mjs runs this same check among its GPUI stages, on its own trigger. */
export const GPUI_FMT = { name: "gpui-fmt", command: "script/fmt", args: ["--check"], cwd: "gpui", timeout: 120_000 };

/**
 * Files outside src-tauri/ that the Rust crate compiles in through
 * `include_str!`/`include_bytes!`, mapped to the .rs files that do: editing
 * one changes what `cargo test` asserts. A `concat!` path keeps only its literal prefix,
 * which then names a directory.
 */
export function rustIncludes() {
  const includes = [];
  const sources = git("ls-files", "-z", "src-tauri/*.rs").split("\0").filter(Boolean);
  for (const source of sources) {
    const text = readFileSync(path.join(repo, source), "utf8");
    for (const match of text.matchAll(/\binclude_(?:str|bytes)!\(\s*(?:concat!\(\s*)?"([^"]+)"/g)) {
      const target = path.posix.normalize(path.posix.join(path.posix.dirname(source), match[1]));
      if (!target.startsWith("src-tauri/")) includes.push({ target, prefix: match[1].endsWith("/"), source });
    }
  }
  return includes;
}

/**
 * Runs one stage in its own process group, so a timeout kills everything it
 * started (pnpm, then Vitest's workers), and resolves with its status and log.
 */
function run({ name, command, args, timeout: timeoutMs, cwd = ".", env = {} }) {
  return new Promise((resolve) => {
    const started = Date.now();
    const child = spawn(command, args, {
      cwd: path.join(repo, cwd),
      detached: true,
      stdio: ["ignore", "pipe", "pipe"],
      env: { ...process.env, FORCE_COLOR: "0", ...env },
    });
    running.add(child);
    let log = "";
    child.stdout.on("data", (chunk) => (log += chunk));
    child.stderr.on("data", (chunk) => (log += chunk));
    let timedOut = false;
    const timer = setTimeout(() => {
      timedOut = true;
      killGroup(child, "SIGTERM");
      setTimeout(() => killGroup(child, "SIGKILL"), 5_000).unref();
    }, timeoutMs);
    // A command that is not installed (cargo off PATH) fails its stage.
    child.on("error", (error) => {
      log += `${error.message}\n`;
    });
    child.on("close", (code) => {
      clearTimeout(timer);
      running.delete(child);
      const file = path.join(logDir, `${name}.log`);
      writeFileSync(file, log);
      resolve({ ok: code === 0 && !timedOut, timedOut, seconds: (Date.now() - started) / 1000, log, file });
    });
  });
}

const running = new Set();
function killGroup(child, signal) {
  try {
    process.kill(-child.pid, signal);
  } catch {
    // Already gone.
  }
}
for (const signal of ["SIGINT", "SIGTERM"]) {
  process.on(signal, () => {
    for (const child of running) killGroup(child, "SIGTERM");
    process.exit(130);
  });
}

/**
 * The head and tail of a long log: compilers report first, test runners last.
 * Oxlint's standing warnings (under the cap) would bury the one error, so a
 * warning line is dropped, and any line is cut to a readable length.
 */
function excerpt(log) {
  const lines = log
    .trimEnd()
    .split("\n")
    .filter((line) => !/^\S+:\d+:\d+: warning /.test(line))
    .map((line) => (line.length > 400 ? `${line.slice(0, 400)}…` : line));
  if (lines.length <= 60) return lines;
  return [...lines.slice(0, 30), `… ${lines.length - 60} lines omitted …`, ...lines.slice(-30)];
}

/** Every file in the index: what `ci:local --full` picks stages from, in place of the diff. */
export function trackedFiles() {
  return git("ls-files", "-z").split("\0").filter((file) => file && existsSync(path.join(repo, file)));
}

/**
 * The documentation link check, for any change that touches a Markdown file.
 * CI's tier skips docs, so `pnpm lint` alone would never see a README-only change.
 */
export function docLinksStage(files) {
  return files.some((file) => file.endsWith(".md"))
    ? { name: "doc-links", why: "relative links in the Markdown documents", command: "node", args: ["scripts/check-doc-links.mjs"], timeout: 60_000 }
    : { name: "doc-links", skip: "no Markdown changed" };
}

/** The stages for these changed files; a skipped one carries its reason. */
export function gateStages(files) {
  const code = files.filter((file) => /^(src|tools|scripts)\/.*\.(ts|tsx|mts|js|jsx|mjs|css|json)$/.test(file));
  const sources = files.filter((file) => /^src\/.*\.tsx?$/.test(file) || file.startsWith("src/locales/"));
  const rust = files.filter((file) => file.startsWith("src-tauri/") && file.endsWith(".rs"));
  const gpuiFmt = files.filter((file) => GPUI_FMT_INPUTS.test(file));
  // The changed sources' own tests and their importers' (scripts/lib/import-graph.mjs);
  // a stylesheet, a JSON file or a deleted file keeps vitest related's whole closure.
  const near = code.length ? nearTests(code, importers(repo)) : { tests: [], unknown: [] };
  const scriptsTests = near.tests.filter((file) => file.startsWith("scripts/"));
  return [
    { name: "lint", why: "oxlint, src and tools", command: "pnpm", args: ["lint"], timeout: 180_000 },
    { name: "knip", why: "unused files, exports and dependencies", command: "pnpm", args: ["knip"], timeout: 180_000 },
    {
      name: "typecheck",
      why: "tsc, app, Node config and island pages",
      command: "sh",
      args: ["-c", "pnpm exec tsc && pnpm exec tsc -p tsconfig.node.json --noEmit && pnpm exec tsc -p gpui/islands"],
      timeout: 300_000,
    },
    sources.length
      ? { name: "i18n", why: "catalog extraction and coverage", command: "pnpm", args: ["i18n:check"], timeout: 300_000 }
      : { name: "i18n", skip: "no source or catalog changed" },
    files.some((file) => PERF_EVIDENCE_INPUTS.test(file))
      ? { name: "perf", why: "benchmark tables against their evidence", command: "pnpm", args: ["perf:evidence"], timeout: 60_000 }
      : { name: "perf", skip: "docs/performance* unchanged" },
    // The GPUI app's copy of the host error catalog is written from the
    // Tauri app's (`scripts/gpui-host-errors.mjs`).
    files.some((file) => HOST_ERROR_INPUTS.test(file))
      ? { name: "host-errors", why: "GPUI host error catalog against src/platform", command: "node", args: ["scripts/gpui-host-errors.mjs", "--check"], timeout: 60_000 }
      : { name: "host-errors", skip: "no host error catalog changed" },
    // The GPUI app's own catalogs stay sorted, one entry per string, and free
    // of what the Lingui catalog already translates.
    files.some((file) => GPUI_CATALOG_INPUTS.test(file))
      ? { name: "gpui-catalog", why: "GPUI translation catalogs sorted, unique, not repeating Lingui", command: "node", args: ["scripts/gpui-catalog.mjs", "--check"], timeout: 60_000 }
      : { name: "gpui-catalog", skip: "no GPUI translation catalog changed" },
    // So are its animated product icons (`scripts/gpui-animated-icons.mjs`).
    files.some((file) => ANIMATED_ICON_INPUTS.test(file))
      ? { name: "animated-icons", why: "GPUI animated icons against src/animated-icons", command: "node", args: ["scripts/gpui-animated-icons.mjs", "--check"], timeout: 120_000 }
      : { name: "animated-icons", skip: "no animated icon changed" },
    // And its symbol palette's glyphs (`scripts/gpui-symbol-glyphs.mjs`).
    files.some((file) => SYMBOL_GLYPH_INPUTS.test(file))
      ? { name: "symbol-glyphs", why: "GPUI symbol palette glyphs against the vocabulary and KaTeX", command: "node", args: ["scripts/gpui-symbol-glyphs.mjs", "--check"], timeout: 60_000 }
      : { name: "symbol-glyphs", skip: "no maths vocabulary or KaTeX changed" },
    files.some((file) => NOTICE_INPUTS.test(file))
      ? { name: "notices", why: "THIRD_PARTY_NOTICES.md against the installed trees", command: "pnpm", args: ["notices:check"], timeout: 120_000 }
      : { name: "notices", skip: "no lockfile, manifest or notice changed" },
    rust.length
      ? {
          name: "rustfmt",
          why: `${rust.length} .rs file(s) under src-tauri/`,
          command: "cargo",
          args: ["fmt", "--manifest-path", "src-tauri/Cargo.toml", "--all", "--", "--check"],
          timeout: 120_000,
        }
      : { name: "rustfmt", skip: "no .rs file under src-tauri/ changed" },
    gpuiFmt.length
      ? { ...GPUI_FMT, why: `GPUI workspace and e2e modules, ${gpuiFmt.length} file(s) under gpui/` }
      : { name: "gpui-fmt", skip: "no .rs file under gpui/ changed" },
    {
      name: "vitest",
      why: `${near.tests.length} test(s) within two imports of ${code.length - near.unknown.length} changed source(s)${near.unknown.length ? `, those related to ${near.unknown.length} other changed file(s)` : ""}, plus ${invariantTests().length} invariant tests`,
      command: "pnpm",
      // A test file given to `vitest related` runs itself.
      args: ["exec", "vitest", "related", "--run", "--passWithNoTests", ...near.unknown, ...near.tests, ...invariantTests()],
      timeout: 900_000,
    },
    scriptsTests.length
      ? { name: "shallow", why: `${scriptsTests.length} scripts test(s) in a one-commit copy with no origin/main, as CI's test job`, command: "node", args: ["scripts/shallow-tests.mjs", ...scriptsTests], timeout: 600_000 }
      : { name: "shallow", skip: "no scripts test near the change" },
  ];
}

/**
 * One stage per name, for a list that joins the gate's stages to signoff's
 * (signoff.mjs, ci-local.mjs): both check the GPUI workspace's formatting, on
 * different triggers. The first stage of a name that runs is kept where it
 * stands; a name no stage runs keeps its first skip line.
 */
export function oncePerName(stages) {
  const kept = new Map();
  stages.forEach((stage, index) => {
    const first = kept.get(stage.name);
    if (first === undefined || (stages[first].skip && !stage.skip)) kept.set(stage.name, index);
  });
  return stages.filter((stage, index) => kept.get(stage.name) === index);
}

/**
 * Runs the stages one after another, printing a line each, and returns how
 * many failed. A stage with `needs` is skipped when the stage it names failed;
 * one with `before`/`after` runs them around itself (signoff's machine-wide
 * lock), and `after` runs however the stage ended. One that `rescues` an
 * earlier stage runs only when that one ran and failed (not when it was
 * skipped), and its pass clears that failure (ci:local's lazy main baseline).
 */
export async function runStages(stages) {
  mkdirSync(logDir, { recursive: true });
  const failedNames = new Set();
  const ran = new Set();
  for (const stage of stages) {
    const unneeded = stage.rescues && !(ran.has(stage.rescues) && failedNames.has(stage.rescues)) && `${stage.rescues} ${ran.has(stage.rescues) ? "passed" : "did not run"}`;
    const skip = stage.skip ?? (unneeded || (failedNames.has(stage.needs) && `${stage.needs} failed`));
    if (skip) {
      console.log(`  ${stage.name.padEnd(10)} skipped  (${skip})`);
      if (!stage.skip && !unneeded) failedNames.add(stage.name);
      continue;
    }
    await stage.before?.();
    let result;
    try {
      result = await run(stage);
    } finally {
      stage.after?.();
    }
    ran.add(stage.name);
    const verdict = result.ok ? "ok" : result.timedOut ? `TIMED OUT after ${stage.timeout / 1000} s` : "FAILED";
    console.log(`  ${stage.name.padEnd(10)} ${verdict.padEnd(8)} ${result.seconds.toFixed(1).padStart(6)} s  (${stage.why})`);
    if (result.ok && stage.rescues) {
      failedNames.delete(stage.rescues);
      console.log(`  ${stage.rescues.padEnd(10)} passes after all (${stage.name})`);
    }
    if (!result.ok) {
      failedNames.add(stage.name);
      console.log(excerpt(result.log).map((line) => `    | ${line}`).join("\n"));
      const relative = path.relative(repo, result.file);
      console.log(`    full log: ${relative.startsWith("..") ? result.file : relative}`);
    }
  }
  return failedNames.size;
}

async function main() {
  const options = parseArgs(process.argv.slice(2));
  const { mergeBase, files } = changedFiles(options.base);
  console.log(`gate:changed: ${files.length} changed file(s) against ${options.base} (${mergeBase.slice(0, 9)})`);
  const failed = await runStages(gateStages(files));
  const included = rustIncludes().filter(({ target, prefix }) => files.some((file) => (prefix ? file.startsWith(target) : file === target)));
  if (files.some((file) => file.startsWith("src-tauri/")) || included.length) {
    const reach = [
      files.some((file) => file.startsWith("src-tauri/")) && "src-tauri/ changed",
      included.length && `${[...new Set(included.map(({ source }) => source))].join(", ")} compiles in ${[...new Set(included.map(({ target }) => target))].join(", ")}`,
    ].filter(Boolean).join("; ");
    console.log(`  rust       not run  (${reach}: the optional \`pnpm signoff\` runs the Rust stages)`);
  }
  console.log(failed ? `gate:changed: ${failed} stage(s) failed` : "gate:changed: ok; release CI runs everything else (`pnpm signoff` is the optional wider local check)");
  process.exitCode = failed ? 1 : 0;
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
  await main().catch((error) => {
    console.error(`gate:changed: ${error.message}`);
    process.exit(1);
  });
}
