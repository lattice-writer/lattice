/**
 * What `pnpm ci:local` (scripts/ci-local.mjs) must run on a Mac for a
 * change, what its `CI-local` trailer then certifies, and whether GitHub's
 * macOS jobs may stand down for it (scripts/ci-tier.mjs `--github`). Both
 * sides read the same tables here, so a trailer is accepted exactly when the
 * stages it records cover what the diff touches.
 *
 * The macOS job groups a trailer can stand for:
 *
 *   rust     ci.yml's macOS `rust` job: clippy -D warnings and cargo test
 *   gpui     gpui.yml's `macos` job: the release build, the unit tests and
 *            the e2e scenario, which a trailer records as `e2e=full` or as
 *            `e2e=smoke+<module>+…` (the smoke flow and those modules)
 *   webkit   ci.yml's perf-bench-webkit shards, which measure the classic
 *            app in WKWebView. Classic macOS is frozen (no Mac user runs it
 *            since 0.20.0), so a change needs them only when it touches the
 *            benchmark itself (touchesWebkitBench); main and tags
 *            still run them on GitHub
 *
 * The e2e a change needs is the smoke flow (open, build, SyncTeX both ways,
 * edits and ⌘S, autosave, a second window, the quit that saves; every
 * `--only` pass runs it) plus, for each GPUI input the branch changes:
 *
 *   1. the module whose scenario file it is (scenario/e2e/<module>.rs or a
 *      file under scenario/e2e/<module>/);
 *   2. else the whole scenario, when an E2E_TABLE row says FULL for it:
 *      what every window is built from stays FULL even where a module's
 *      `covers` names it (gpui/patches/ for overlay_exits, lattice-ui's
 *      fonts.rs for open_failure), since a module's own run cannot show the
 *      rest of the app is unharmed;
 *   3. else the modules whose `covers` list names it
 *      (scripts/gpui-e2e-modules.mjs reads them from the scenario);
 *   4. else what the first matching E2E_TABLE row says;
 *   5. else the modules that exercise its directory (dirModules): those whose
 *      covers name something under the file's own module directory (x/ for
 *      x.rs), else under its directory, walking up to the crate's src/ but
 *      not to src/ itself, since every module is under that;
 *   6. else the whole scenario. A file no module comes near (a top-level
 *      file of lattice-gpui's src/, the terminal) can break any module, and
 *      the trailer tells GitHub its macOS job need not run, so it runs
 *      everything.
 *
 * A commit that changes only text on top of a gated commit (TEXT_ONLY: the
 * documentation, the release notes, the user guide and the i18n catalogs)
 * takes the docs-only profile instead (docsGate): the build and the tests
 * that read those files, no e2e and no WebKit benchmark, and a trailer
 * `CI-local: macos <tree> docs from=<gate>` that stands for whatever the
 * gate's own trailer stood for (resolveCover), release paths included, as
 * long as the gate is an ancestor and everything since it is TEXT_ONLY. Any
 * other file since the gate, a gate without a trailer for its own tree, or a
 * gate that is itself a docs-only pass, and it does not hold: the full gate.
 *
 * Release paths (RELEASE_PATHS) always take the full gate, so only a trailer
 * that records it (`rust gpui e2e=full`, written by `pnpm ci:local`
 * for such a diff) stands for their macOS jobs; a tree-only trailer from
 * before the stages were recorded does not. A tag still runs every job on
 * GitHub, trailer or not (scripts/ci-tier.mjs), which is where a release is
 * built and published.
 */
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { ACTIONS_FILE, actionsDiff, actionsNeeds } from "./gpui-actions-e2e.mjs";
import { KNOWN_FAILURES_FILE, knownFailuresDiff, readModules } from "./gpui-e2e-modules.mjs";
import { codeStream, streamable } from "./lib/token-stream.mjs";
import { harnessInputs } from "./perf-bench/harness-inputs.mjs";

export const FULL = "full";

// The WebKit benchmark's own code (ci-tier's PERF_BENCH_INPUTS): a change to
// it, or to a file the bench imports (harnessInputs), runs the benchmark. A
// dependency bump (package.json, the lockfile, the pnpm setup) does not: it
// is measured on main.
const WEBKIT_BENCH_TOOLING = /^(scripts\/perf-bench(\.mjs|\/)|tools\/(mock-backend|perf-bench)\/|\.github\/actions\/bench-page\/)/;
const NOT_BENCH_TOOLING = /^(src\/|package\.json$|pnpm-lock\.yaml$|\.github\/actions\/setup-pnpm\/)/;

const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
// Comments a tool reads: a type checker's, a linter's or formatter's, a
// bundler's or the test runner's directive, clippy's SAFETY note.
const DIRECTIVE = /^#!|@(ts-|vitest-|jest-|jsx|vite-ignore|__PURE__)|#__PURE__|<reference|eslint|oxlint|prettier|biome|webpack|rustfmt|clippy|SAFETY:|noqa|pragma|cspell/;
// A diff this wide is not a comment fix; reading every file would only slow the plan.
const COMMENT_SCAN_MAX = 200;
// Each base's text of a file, read once per run (macosNeeds and the gate ask more than once).
const baseTexts = new Map();

/**
 * Whether the change to `file` from `base` to the working tree is only
 * comments and the spacing between tokens, so building and linting it is the
 * whole check: its code streams (scripts/lib/token-stream.mjs, for
 * JavaScript, TypeScript, Rust and CSS) are the same before and after, and so
 * are its directive comments (DIRECTIVE). A new, deleted or unreadable file,
 * or any other language, is not.
 */
export function commentOnlyEdit(base, file, cwd = repoRoot) {
  if (!streamable(file)) return false;
  const key = `${cwd}\0${base}\0${file}`;
  try {
    if (!baseTexts.has(key)) baseTexts.set(key, execFileSync("git", ["show", `${base}:${file}`], { cwd, encoding: "utf8", maxBuffer: 64 * 1024 * 1024, stdio: ["ignore", "pipe", "ignore"] }));
    const before = baseTexts.get(key);
    const after = readFileSync(path.join(cwd, file), "utf8");
    const directives = (text) => text.split("\n").filter((line) => DIRECTIVE.test(line)).map((line) => line.trim()).join("\n");
    return codeStream(file, before) === codeStream(file, after) && directives(before) === directives(after);
  } catch {
    // A file new since base, or unreadable: code.
    return false;
  }
}

/** The changed files whose change is only comments and spacing (commentOnlyEdit); none for a diff over COMMENT_SCAN_MAX files. */
function commentOnlyEdits(base, files, cwd = repoRoot) {
  if (!base || files.length > COMMENT_SCAN_MAX) return new Set();
  return new Set(files.filter((file) => streamable(file) && existsSync(path.join(cwd, file)) && commentOnlyEdit(base, file, cwd)));
}

/** Whether these files change the WebKit benchmark itself. */
export function touchesWebkitBench(files) {
  if (files.some((file) => WEBKIT_BENCH_TOOLING.test(file))) return true;
  const inputs = new Set(harnessInputs().filter((file) => !NOT_BENCH_TOOLING.test(file)));
  return files.some((file) => inputs.has(file));
}

// What ships or signs a release: the release workflows, the bundle
// configuration, entitlements, Info.plist and icons, the updater in both
// apps, and the scripts that fetch, sign, package, prune or publish what a
// release bundles.
export const RELEASE_PATHS =
  /^(\.github\/workflows\/(release|release-cache|gpui-package|windows-installer|macos-intel|macos-intel-retry|linux-appimage)\.yml$|src-tauri\/tauri[^/]*\.conf\.json$|src-tauri\/(Entitlements|Info)\.plist$|src-tauri\/(icons|macos)\/|gpui\/script\/fetch-pdfium$|gpui\/crates\/lattice-gpui\/src\/updater(\.rs$|\/)|src\/telemetry\/app-updater\.tsx$|scripts\/release-[^/]+\.sh$|scripts\/(add-updater-platform|normalize-updater-manifest|gpui-bundle|publish-windows-installer|bump-version|windows-package|release-notes)\.mjs$|scripts\/lib\/(codesign|windows-package|node-runtime|runtime-prune)\.mjs$)/;

const MODULE_COVERS = readModules();
// The modules that open a webview island: what a change to the Tauri
// modules the islands are built from can reach.
const ISLAND_MODULES = [...MODULE_COVERS].filter(([, covers]) => covers.some((prefix) => prefix.startsWith("gpui/islands/") || prefix.startsWith("gpui/crates/lattice-webview/"))).map(([name]) => name);
const AGENT_MODULES = [...new Set([...ISLAND_MODULES, ...[...MODULE_COVERS.keys()].filter((name) => name.startsWith("agent"))])];
// The modules whose covers name the island pages' build config, which
// gpui/script/build-islands runs and nothing else.
const ISLAND_CONFIG_MODULES = [...MODULE_COVERS].filter(([, covers]) => covers.some((prefix) => "gpui/islands/vite.config.ts".startsWith(prefix))).map(([name]) => name);

/**
 * The one table from crates and paths to e2e modules: a list of modules
 * ([] for the smoke flow alone) or FULL. A FULL row wins over a module's
 * `covers`; the others apply to files no `covers` names. The first
 * matching row wins; a file no row and no `covers` matches needs FULL.
 */
/**
 * Files the macOS scenario cannot show apart from the smoke flow, though
 * another platform's may: code compiled only for Linux or Windows, and the
 * Tauri modules' catalogs, which no island module reads in Chinese. Kept out
 * of E2E_TABLE, whose empty rows the Windows and Linux tiers read as files no
 * e2e step reads anywhere (windows-e2e-tier.mjs NO_STEP).
 */
// ci:local's own driver too (LATA-165): no step reads it, its unit tests
// check it, and the smoke flow shows it still builds and runs the app, where a
// whole e2e held the in-app lock past 30 minutes. Not this selector, whose
// table must never judge its own edit.
const MACOS_SMOKE = [/^gpui\/crates\/lattice-gpui\/src\/native_(linux|windows)\.rs$/, /^src\/locales\//, /^\.github\/workflows\/gpui\.yml$/, /^scripts\/ci-local\.mjs$/];

/**
 * lattice-core's LaTeX build: how latexmk is invoked (latex.rs), the build
 * itself and where its files go (latex/build.rs, latex/build/, the hidden
 * layout in latex/aux_files.rs). The modules that build TeX and read what
 * a build leaves (its PDF, SyncTeX map, .aux, diagnostics) show it; the
 * rest of lattice-core stays FULL.
 */
const LATEX_BUILD = /^src-tauri\/lattice-core\/src\/latex(\.rs|\/build\.rs|\/aux_files\.rs|\/build\/(?!(.*_)?tests?\.rs$)[^/]+\.rs)$/;
const TEX_BUILD_MODULES = ["build_flow", "build_marks", "compile_repair", "pdf_compounds", "pdf_sync_polish", "project_entry", "watched_builds"];

export const E2E_TABLE = [
  // The Overleaf mock servers only the overleaf module's steps start
  // (scenario/e2e/overleaf/); the mocks use one another, nothing else does.
  [/^gpui\/crates\/lattice-gpui\/src\/scenario\/overleaf(_[a-z]+)?_mock\.rs$/, ["overleaf"]],
  // The stand-alone guards the nightly runs after the e2e (scenario/idle.rs,
  // scenario/typing.rs, script/idle-guard, script/typing-guard), and the
  // Agent panel with a real model, which only a person runs
  // (scenario/e2e/agent_live.rs, script/agent-live): scenarios of their own
  // that no e2e module runs, so the smoke flow alone; each is checked by
  // running it.
  [/^gpui\/(crates\/lattice-gpui\/src\/scenario\/((idle|typing)\.rs|e2e\/agent_live\.rs)|script\/((idle|typing)-guard|agent-live))$/, []],
  // The scenario's own harness, runner and fixture: every module runs on them.
  [/^gpui\/crates\/lattice-gpui\/src\/scenario(\.rs$|\/(?!overleaf(_[a-z]+)?_mock\.rs$|(idle|typing)\.rs$|e2e\/agent_live\.rs$))/, FULL],
  [/^gpui\/(script\/e2e|fixtures\/)/, FULL],
  // Read by no scenario step: documentation, unit tests, benches, the
  // parity report and the compatibility notes.
  [/^gpui\/.*\.md$/, []],
  [/^gpui\/crates\/[^/]+\/(tests|benches)\//, []],
  [/^gpui\/crates\/[^/]+\/src\/(.*\/)?tests?(\.rs$|\/)/, []],
  [/^gpui\/parity\//, []],
  // The host errors' translations, generated from the Tauri app's catalog
  // (scripts/gpui-host-errors.mjs; gate:changed checks it is current, and
  // host_errors.rs's unit tests read it): no step reads a host error in
  // another language than English, where the text is shown as written, so
  // those checks, not a step, are what catch a broken catalog.
  [/^gpui\/crates\/lattice-gpui\/src\/host_errors\/catalog\.rs$/, []],
  // lattice-core's and lattice-theme's unit tests, which no window runs.
  [/^src-tauri\/lattice-(core|theme)\/(tests\/|src\/(.*\/)?tests?(\.rs$|\/))/, []],
  [/^THIRD_PARTY_NOTICES\.md$/, []],
  // What every window is built from.
  [/^gpui\/patches\//, FULL],
  // The vendored crates under compat/: gpui-fast, the GPUI every window is
  // drawn with, gpui-pre and libsqlite3-sys. Their notes are read by nothing.
  [/^gpui\/compat\/(?!.*\.md$)/, FULL],
  [/^gpui\/(Cargo\.(toml|lock)|rust-toolchain\.toml|\.cargo\/)/, FULL],
  [/^gpui\/crates\/[^/]+\/(Cargo\.toml|build\.rs|src\/(main|lib)\.rs)$/, FULL],
  [/^gpui\/crates\/lattice-gpui\/src\/app\.rs$/, FULL],
  // lattice-i18n's code; its catalogs are text, below.
  [/^gpui\/crates\/(lattice-ui\/|lattice-i18n\/(?!locales\/))/, FULL],
  // The window's root view (shell.rs and the files it is split into: every
  // command's handler, every panel's drawing, the part registry) and the
  // native input and private pasteboard every module's clicks, keys and
  // pastes go through. A module covering some other file of shell/ is no
  // evidence these are exercised (dirModules). shell/actions.rs, the command
  // bindings, is read hunk by hunk instead when its diff can be
  // (scripts/gpui-actions-e2e.mjs); this row is for when it cannot.
  [/^gpui\/crates\/lattice-gpui\/src\/(shell\.rs|shell\/(actions|views|parts|workspaces|entries|ground|editor_events)\.rs|native\.rs)$|^gpui\/crates\/lattice-gpui\/src\/native\//, FULL],
  // The LaTeX build's own test modules (#[cfg(test)] in build.rs).
  [/^src-tauri\/lattice-core\/src\/latex\/build\/[a-z_]+_tests\.rs$/, []],
  [LATEX_BUILD, TEX_BUILD_MODULES],
  [/^src-tauri\/lattice-(core|theme)\/(?!tests\/|src\/(.*\/)?tests?(\.rs$|\/))(?!src\/latex(\.rs|\/build\.rs|\/aux_files\.rs|\/build\/[^/]+\.rs)$)/, FULL],
  [/^design-system\//, FULL],
  // lattice-i18n's string catalogs: the build and the unit tests check them
  // (lattice-i18n's coverage test), settings and find_in_file read zh-CN
  // strings, and the rest of the strings as shown are left to the nightly
  // full gate.
  [/^gpui\/crates\/lattice-i18n\/locales\//, ["settings", "find_in_file"]],
  // Project find and replace, which the documents module drives
  // (shell/documents.rs) and find_in_file shares.
  [/^gpui\/crates\/lattice-gpui\/src\/search\/(find|replace)\.rs$/, ["documents", "find_in_file"]],
  // The shared search field: the shortcut sheet, project find and replace,
  // and the pickers type into it.
  [/^gpui\/crates\/lattice-gpui\/src\/search\/field\.rs$/, ["documents", "find_in_file", "focus_trap", "insert_pickers", "shortcut_sheet"]],
  // Crates one part of the scenario exercises.
  [/^gpui\/crates\/lattice-board(-core)?\//, ["drawing_drop", "structured"]],
  [/^gpui\/crates\/lattice-webview\//, ISLAND_MODULES],
  [/^gpui\/script\/build-islands$/, ISLAND_CONFIG_MODULES],
  // The Tauri app's modules the webview islands are built from
  // (gpui/islands/vite.config.ts; GPUI_INPUTS in ci-tier.mjs lists them).
  [/^src\/agent\//, AGENT_MODULES],
  [/^src\//, ISLAND_MODULES],
];

/**
 * The modules that exercise the directory of a file no `covers` names
 * (never for lattice-gpui's shell/):
 * those covering something under its own module directory (`x/` for
 * `x.rs`), else under the nearest directory above it that any module covers
 * something in, stopping short of the crate's `src/`, else the module named
 * for the file or one of its directories. [] when none does.
 */
export function dirModules(file, covers = MODULE_COVERS) {
  const src = /^gpui\/crates\/[^/]+\/src\//.exec(file)?.[0];
  // shell/ holds the root view's feature flows: a module covering one of
  // them says nothing about another, so one no covers names runs it all.
  if (!src || file.startsWith("gpui/crates/lattice-gpui/src/shell/")) return [];
  const prefixes = [file.replace(/\.rs$/, "/")];
  for (let dir = file.slice(0, file.lastIndexOf("/") + 1); dir.length > src.length; dir = dir.slice(0, dir.slice(0, -1).lastIndexOf("/") + 1)) prefixes.push(dir);
  for (const prefix of prefixes) {
    const found = [...covers].filter(([, list]) => list.some((cover) => cover.startsWith(prefix))).map(([module]) => module);
    if (found.length) return found;
  }
  // A module named for the file or a directory it is in (card_previews/math_page.rs).
  const names = file.slice(src.length).replace(/\.rs$/, "").split("/").reverse();
  const named = names.find((name) => covers.has(name));
  return named ? [named] : [];
}

/**
 * The e2e these GPUI inputs need: `full`, or the modules beyond the smoke
 * flow, with the files behind each choice. `actions` is what the diff of the
 * shell's command bindings needs (actionsNeeds in scripts/gpui-actions-e2e.mjs),
 * which stands in for that file's FULL row when it could be read.
 */
export function e2eNeeds(gpuiFiles, covers = MODULE_COVERS, actions = null, known = null) {
  const scenario = "gpui/crates/lattice-gpui/src/scenario/e2e/";
  const why = {};
  const fullBecause = [];
  for (const file of gpuiFiles) {
    const picked = new Set();
    if (file === ACTIONS_FILE && actions && !actions.full) {
      for (const module of actions.modules) (why[module] ??= []).push(file);
      continue;
    }
    if (file === KNOWN_FAILURES_FILE && known && !known.full) {
      for (const module of known.modules) (why[module] ??= []).push(file);
      continue;
    }
    const stem = file.startsWith(scenario) ? file.slice(scenario.length).split("/")[0].replace(/\.rs$/, "") : null;
    if (stem && covers.has(stem)) picked.add(stem);
    else if (E2E_TABLE.some(([pattern, need]) => need === FULL && pattern.test(file))) {
      fullBecause.push(file);
      continue;
    }
    // The LaTeX build reaches every TeX module, even where one module's covers name the file.
    if (LATEX_BUILD.test(file)) for (const module of TEX_BUILD_MODULES) picked.add(module);
    if (!picked.size) {
      for (const [module, prefixes] of covers) {
        if (prefixes.some((prefix) => file.startsWith(prefix))) picked.add(module);
      }
    }
    if (!picked.size) {
      const row = MACOS_SMOKE.some((pattern) => pattern.test(file)) ? [null, []] : E2E_TABLE.find(([pattern]) => pattern.test(file));
      const near = row ? [] : dirModules(file, covers);
      if (row?.[1] === FULL || (!row && !near.length)) {
        fullBecause.push(file);
        continue;
      }
      for (const module of row ? row[1] : near) picked.add(module);
    }
    for (const module of picked) (why[module] ??= []).push(file);
  }
  return { full: fullBecause.length > 0, modules: Object.keys(why).sort(), why, fullBecause };
}

/**
 * What each macOS job group needs for this tier (`ciTier` in
 * scripts/ci-tier.mjs) and its files. With `base`, a change to the shell's
 * command bindings is read hunk by hunk against it (scripts/gpui-actions-e2e.mjs),
 * and a file whose change is only comments and whitespace (commentOnlyEdit)
 * picks no e2e and no WebKit benchmark: its build and lint stages check it,
 * and the nightly runs the whole scenario; so does an input no macOS run can
 * show (the tier's `macosInert`). When that leaves no GPUI file, the GPUI job
 * runs no e2e (`e2e` null).
 */
export function macosNeeds(tier, files, base = null) {
  const inert = commentOnlyEdits(base, [...new Set([...tier.gpuiFiles, ...files])]);
  for (const file of tier.macosInert) inert.add(file);
  const gpuiFiles = tier.gpuiFiles.filter((file) => !inert.has(file));
  const diff = base && gpuiFiles.includes(ACTIONS_FILE) ? actionsDiff(base) : null;
  const e2e = tier.full ? { full: true, modules: [], why: {}, fullBecause: ["full run"] } : gpuiFiles.length || !tier.gpuiFiles.length ? e2eNeeds(gpuiFiles, MODULE_COVERS, diff && actionsNeeds(diff, MODULE_COVERS), base && gpuiFiles.includes(KNOWN_FAILURES_FILE) ? knownFailuresDiff(base) : null) : null;
  return {
    rust: tier.jobs.rust,
    gpui: tier.jobs.gpui,
    e2e: tier.jobs.gpui ? e2e : null,
    webkit: tier.jobs["perf-bench"] && touchesWebkitBench(files.filter((file) => !inert.has(file))),
    release: files.filter((file) => RELEASE_PATHS.test(file)),
  };
}

/**
 * The trailer for a pass that ran these groups: `CI-local: macos <tree> rust
 * gpui e2e=… webkit [regate=<sha>]`, or for a docs-only pass on top of a
 * gate `CI-local: macos <tree> docs from=<gate sha>`.
 */
export function formatTrailer(tree, cover) {
  if (cover.docs) return `CI-local: macos ${tree} docs from=${cover.from}`;
  const e2e = cover.e2e === FULL ? "e2e=full" : cover.e2e ? `e2e=${["smoke", ...cover.e2e].join("+")}` : null;
  const tokens = [cover.rust && "rust", cover.gpui && "gpui", cover.gpui && e2e, cover.webkit && "webkit", cover.regate && `regate=${cover.regate}`].filter(Boolean);
  return `CI-local: macos ${tree}${tokens.length ? ` ${tokens.join(" ")}` : ""}`;
}

/**
 * The last `CI-local: macos` trailer in a commit message (`line` is the
 * trailer itself), or null. One that
 * names only the tree, as ci:local printed before it recorded its stages,
 * stands for every macOS job, as it did then.
 */
export function parseTrailer(message) {
  const lines = [...message.matchAll(/^CI-local:[ \t]*macos[ \t]+([0-9a-f]{7,40})((?:[ \t]+[a-z0-9=+_-]+)*)[ \t]*$/gim)];
  if (!lines.length) return null;
  const [line, tree, rest] = lines.at(-1);
  const tokens = rest.trim().split(/\s+/).filter(Boolean);
  if (!tokens.length) return { line, tree, rust: true, gpui: true, e2e: FULL, webkit: true, regate: null, legacy: true, docs: false, from: null };
  const cover = { line, tree, rust: false, gpui: false, e2e: null, webkit: false, regate: null, legacy: false, docs: false, from: null };
  for (const token of tokens) {
    if (token === "rust" || token === "gpui" || token === "webkit" || token === "docs") cover[token] = true;
    else if (token.startsWith("from=")) cover.from = token.slice(5);
    else if (token === "e2e=full") cover.e2e = FULL;
    else if (token.startsWith("e2e=")) cover.e2e = token.slice(4).split("+").filter((module) => module && module !== "smoke");
    else if (token.startsWith("regate=")) cover.regate = token.slice(7);
  }
  return cover;
}

/**
 * Whether a trailer records every stage of the full gate, as a release path
 * needs. The WebKit benchmark is not one (macosNeeds); one the change needs
 * is checked as its own group.
 */
export function fullCover(cover) {
  return Boolean(cover && !cover.legacy && cover.rust && cover.gpui && cover.e2e === FULL);
}

/** Whether a recorded e2e stands for the one a change needs. */
export function e2eCovered(recorded, needed) {
  if (!needed || recorded === FULL) return true;
  if (!recorded || needed.full) return false;
  return needed.modules.every((module) => recorded.includes(module));
}

/**
 * Which macOS job groups a trailer lets GitHub skip, each with the reason
 * when it cannot. A group the change does not need counts as covered.
 */
export function coveredJobs(cover, needs) {
  const result = {};
  for (const group of ["rust", "gpui", "webkit"]) {
    let reason = null;
    if (!needs[group]) reason = null;
    else if (!cover) reason = "no CI-local trailer names this tree";
    else if (needs.release.length && !fullCover(cover)) reason = `release paths changed (${needs.release.slice(0, 3).join(", ")}) and the trailer does not record the full gate (rust gpui e2e=full)`;
    else if (!cover[group]) reason = `the trailer records no ${group} stage`;
    else if (group === "gpui" && !e2eCovered(cover.e2e, needs.e2e)) {
      reason = needs.e2e.full ? `the change needs the whole e2e (${needs.e2e.fullBecause.slice(0, 3).join(", ")})` : `the trailer's e2e lacks ${needs.e2e.modules.filter((module) => !cover.e2e?.includes(module)).join(", ")}`;
    }
    result[group] = reason ? { covered: false, reason } : { covered: true };
  }
  return result;
}

const gitIn = (cwd) => (...args) => execFileSync("git", args, { cwd, encoding: "utf8", maxBuffer: 64 * 1024 * 1024, stdio: ["ignore", "pipe", "ignore"] }).trim();

/**
 * Whether HEAD is a passing gate plus merges of main and nothing else, so a
 * build-and-unit-test pass can re-certify it. Walks HEAD's first parents
 * back to the newest commit whose CI-local trailer names its own tree (the
 * gate), and holds when:
 *
 *   - HEAD and every commit after the gate is a merge whose second parent
 *     is on `base` (origin/main);
 *   - no file the branch changes (the gate against its merge base with the
 *     newest merged main commit) is one main changed in between;
 *   - HEAD's tree is the clean merge of the gate and that main commit
 *     (`git merge-tree`), so nothing was edited by hand in the merge.
 *
 * Returns `{ ok: true, gate, cover, mainCommit, branchFiles }`, or
 * `{ ok: false, reason }`.
 */
export function mainMergeRegate({ base = "origin/main", cwd = process.cwd(), maxMerges = 20 } = {}) {
  const git = gitIn(cwd);
  const parents = (sha) => git("rev-list", "--parents", "-n", "1", sha).split(/\s+/).slice(1);
  const head = git("rev-parse", "HEAD");
  let commit = head;
  let mainCommit = null;
  for (let merges = 0; merges <= maxMerges; merges += 1) {
    const cover = parseTrailer(git("log", "-1", "--format=%B", commit));
    if (cover && git("rev-parse", `${commit}^{tree}`).startsWith(cover.tree)) {
      if (commit === head) return { ok: false, reason: "HEAD carries a trailer for its own tree already" };
      const branchBase = git("merge-base", commit, mainCommit);
      const list = (from, to) => git("-c", "core.quotePath=false", "diff", "--no-renames", "--name-only", from, to).split("\n").filter(Boolean);
      const branchFiles = list(branchBase, commit);
      const mainFiles = new Set(list(branchBase, mainCommit));
      const overlap = branchFiles.filter((file) => mainFiles.has(file));
      if (overlap.length) return { ok: false, reason: `main changed ${overlap.length} file(s) the branch changes too (${overlap.slice(0, 3).join(", ")})` };
      let merged;
      try {
        merged = git("merge-tree", "--write-tree", commit, mainCommit).split("\n")[0];
      } catch {
        return { ok: false, reason: "the gate and main do not merge cleanly" };
      }
      if (merged !== git("rev-parse", "HEAD^{tree}")) return { ok: false, reason: "HEAD's tree is not the clean merge of the gate and main" };
      return { ok: true, gate: commit, cover, mainCommit, branchFiles };
    }
    const [first, second, ...more] = parents(commit);
    if (!second || more.length) return { ok: false, reason: commit === head ? "HEAD is not a merge" : `${commit.slice(0, 9)} is neither a passing gate nor a merge of main` };
    try {
      git("merge-base", "--is-ancestor", second, base);
    } catch {
      return { ok: false, reason: `${commit.slice(0, 9)} merges ${second.slice(0, 9)}, which is not on ${base}` };
    }
    mainCommit ??= second;
    commit = first;
  }
  return { ok: false, reason: `no passing gate within ${maxMerges} merges of HEAD` };
}

/**
 * What a docs-only pass may change on top of a gated commit: the
 * documentation (docs/, the user guide under docs/guide/, gpui/docs/,
 * top-level Markdown but THIRD_PARTY_NOTICES.md), the release notes
 * (.github/release-notes/*.md, src/release-notes/*.json) and the i18n
 * catalogs (src/locales/<lang>/*, lattice-i18n's locales/<lang>/*.po). A
 * path not named here is not text, so a docs-only pass fails closed.
 */
export const TEXT_ONLY = /^(docs\/.+|gpui\/docs\/.+|\.github\/release-notes\/[^/]+\.md|src\/release-notes\/[^/]+\.json|src\/locales\/[^/]+\/[^/]+\.(json|po)|gpui\/crates\/lattice-i18n\/locales\/[^/]+\/[^/]+\.po|(?!THIRD_PARTY_NOTICES\.md$)[^/]+\.md)$/;

const isGate = (cover, tree) => Boolean(cover && !cover.docs && !cover.legacy && tree.startsWith(cover.tree));

/**
 * The newest commit on HEAD's first-parent line whose CI-local trailer names
 * its own tree and records its stages (not a docs-only pass, not a bare
 * tree), or null.
 */
export function findGate({ cwd = process.cwd(), maxCommits = 50 } = {}) {
  const git = gitIn(cwd);
  for (const sha of git("rev-list", "--first-parent", `--max-count=${maxCommits}`, "HEAD").split("\n").filter(Boolean)) {
    if (isGate(parseTrailer(git("log", "-1", "--format=%B", sha)), git("rev-parse", `${sha}^{tree}`))) return sha;
  }
  return null;
}

/**
 * Whether a docs-only pass may stand on `gate`: it is a commit and an
 * ancestor of `to`, its trailer names its own tree and records its stages,
 * and every file changed since it (in the working tree and untracked ones
 * too with `worktree`) is TEXT_ONLY. Returns `{ ok: true, gate, cover,
 * files }` with the gate's cover and the text files, or `{ ok: false,
 * reason }`.
 */
export function docsGate(gate, { cwd = process.cwd(), to = "HEAD", worktree = false } = {}) {
  const git = gitIn(cwd);
  let sha;
  try {
    sha = git("rev-parse", "--verify", "--quiet", `${gate}^{commit}`);
  } catch {
    return { ok: false, reason: `the gate ${gate} is not a commit in this checkout` };
  }
  try {
    git("merge-base", "--is-ancestor", sha, to);
  } catch {
    return { ok: false, reason: `the gate ${sha.slice(0, 9)} is not an ancestor of ${to}` };
  }
  const cover = parseTrailer(git("log", "-1", "--format=%B", sha));
  if (!isGate(cover, git("rev-parse", `${sha}^{tree}`))) return { ok: false, reason: `${sha.slice(0, 9)} carries no CI-local trailer that names its own tree and records its stages` };
  const list = (...args) => git("-c", "core.quotePath=false", ...args).split("\n").filter(Boolean);
  const files = worktree ? [...new Set([...list("diff", "--no-renames", "--name-only", sha), ...list("ls-files", "--others", "--exclude-standard")])] : list("diff", "--no-renames", "--name-only", sha, to);
  const other = files.filter((file) => !TEXT_ONLY.test(file));
  if (other.length) return { ok: false, reason: `${other.length} file(s) since the gate at ${sha.slice(0, 9)} are not docs, release notes, the user guide or i18n strings (${other.slice(0, 3).join(", ")})` };
  return { ok: true, gate: sha, cover, files };
}

/**
 * The cover a head commit's trailer stands for. An ordinary trailer stands
 * for itself. A docs-only one (`docs from=<gate>`) stands for its gate's
 * cover when docsGate holds for it, and `docsFiles` lists the text files
 * the docs-only pass checked, which the gate's cover need not cover; when
 * it does not hold the cover is null, with the reason.
 */
export function resolveCover(cover, { cwd = process.cwd() } = {}) {
  if (!cover?.docs) return { cover, docsFiles: [], reason: null };
  if (!cover.from) return { cover: null, docsFiles: [], reason: "the docs-only trailer names no gate (from=)" };
  const check = docsGate(cover.from, { cwd });
  if (!check.ok) return { cover: null, docsFiles: [], reason: check.reason };
  return { cover: { ...check.cover, line: cover.line, tree: cover.tree, docs: false, from: check.gate }, docsFiles: check.files, reason: null };
}
