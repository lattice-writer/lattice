// @vitest-environment node
import { existsSync, readFileSync, readdirSync } from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";
import { execFileSync } from "node:child_process";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { reviewRun } from "./ci-event.mjs";
import { CI_CONTROL, CI_CONTROL_TESTS, CODE_THEME_INPUTS, GPUI_INPUTS, JOBS, TOKEN_INPUTS, ciTier, eventKind, knownFailuresInert, localMacosPass, macosE2eOnly, macosExcusesKept, trailerHonoured, wantsFull, webkitSkip } from "./ci-tier.mjs";

const repo = path.resolve(import.meta.dirname, "..");

const scan = {
  testReads: [
    { test: "src/platform/host-error-catalog.test.ts", read: "src-tauri/src" },
    { test: "src/editor/markdown/spec.test.ts", read: "docs/visual-editor-spec.md" },
  ],
  rustTargets: [{ target: "src/styles/titlebar.css", prefix: false }],
  gpuiTargets: ["THIRD_PARTY_NOTICES.md"],
  harness: ["scripts/perf-bench/smoke.test.mjs"],
};
const running = (files) => {
  const tier = ciTier(files, { scan });
  return { on: JOBS.filter((job) => tier.jobs[job]), files: tier.vitestFiles, docsOnly: tier.docsOnly };
};

describe("ci-tier", () => {
  it("runs nothing for documentation", () => {
    expect(running(["docs/agent-validation.md", "README.md", "gpui/docs/design-system.md", ".github/ISSUE_TEMPLATE/bug.yml", "LICENSE"])).toEqual({ on: [], files: [], docsOnly: true });
  });

  it("runs the tests that name a document, and nothing else", () => {
    expect(running(["docs/visual-editor-spec.md"])).toEqual({ on: ["vitest"], files: ["src/editor/markdown/spec.test.ts"], docsOnly: false });
  });

  it("runs the Rust jobs and only the tests that read Rust sources for a Rust change", () => {
    expect(running(["src-tauri/src/lib.rs"])).toEqual({ on: ["vitest", "rust"], files: ["src/platform/host-error-catalog.test.ts"], docsOnly: false });
    expect(running(["src-tauri/Cargo.lock"]).on).toEqual(["lint-build", "rust"]);
  });

  it("runs the lint-and-build job, which checks the catalogs, for a GPUI translation catalog", () => {
    expect(running(["gpui/crates/lattice-i18n/locales/zh-CN/pdf.po"]).on).toContain("lint-build");
  });

  it("runs the lint-and-build job, which type checks the island pages, for a change to one", () => {
    expect(running(["gpui/islands/agent/settings.tsx"]).on).toEqual(["lint-build", "gpui"]);
  });

  it("runs only gpui.yml for a GPUI change, and both apps for lattice-core", () => {
    expect(running(["gpui/crates/lattice-gpui/src/main.rs"]).on).toEqual(["gpui"]);
    expect(running(["src-tauri/lattice-core/src/lib.rs"]).on).toEqual(["rust", "gpui"]);
  });

  it("runs gpui.yml for every crate outside gpui/ the GPUI workspace builds", () => {
    const crates = new Set();
    const visit = (dir) => {
      const manifest = path.join(repo, dir, "Cargo.toml");
      if (crates.has(dir) || !existsSync(manifest)) return;
      crates.add(dir);
      for (const [, dependency] of readFileSync(manifest, "utf8").matchAll(/path\s*=\s*"([^"]+)"/g)) {
        visit(path.relative(repo, path.join(repo, dir, dependency)).split(path.sep).join("/"));
      }
    };
    visit("gpui");
    for (const crate of readdirSync(path.join(repo, "gpui", "crates"))) visit(`gpui/crates/${crate}`);
    const outside = [...crates].filter((dir) => !dir.startsWith("gpui"));
    expect(outside).toContain("src-tauri/lattice-core");
    expect(outside.filter((dir) => !GPUI_INPUTS.test(`${dir}/src/lib.rs`))).toEqual([]);
  });

  // Intent: a pull request that changes what the native app's token files are
  // made of, or the files themselves, checks that they agree.
  it("checks the generated tokens only for a change to what they are made of", () => {
    const touched = ["design-system/tokens.json", "design-system/code-themes.json", "gpui/crates/lattice-ui/src/tokens/syntax.rs", "gpui/crates/lattice-ui/src/tokens_codegen.rs", "gpui/script/check-tokens", ".github/workflows/gpui.yml"];
    expect(touched.filter((file) => !TOKEN_INPUTS.test(file))).toEqual([]);
    expect(["design-system/tokens.css", "gpui/crates/lattice-ui/src/lib.rs", "gpui/crates/lattice-gpui/src/main.rs"].filter((file) => TOKEN_INPUTS.test(file))).toEqual([]);
  });

  // Intent: a pull request that changes what the code theme export is made of,
  // or the export itself, checks that they agree.
  it("checks the code theme export for a change to what it is made of", () => {
    const touched = ["src/settings/code-themes.ts", "src/settings/theme-customization.ts", "design-system/code-themes.json", "design-system/code-themes.mjs"];
    expect(touched.filter((file) => !CODE_THEME_INPUTS.test(file))).toEqual([]);
  });

  it("runs the frontend jobs for anything else, and every test file", () => {
    expect(running(["src/App.tsx"])).toEqual({ on: ["vitest", "lint-build", "perf-bench"], files: [], docsOnly: false });
    expect(running(["scripts/lint.mjs"]).on).toEqual(["vitest", "lint-build"]);
    expect(running(["src/editor/board/board.tsx"]).on).toEqual(["vitest", "lint-build", "perf-bench", "gpui"]);
    expect(running(["src/styles/titlebar.css"]).on).toEqual(["vitest", "lint-build", "perf-bench", "rust"]);
  });

  it("keeps the self-contained projects to their own jobs", () => {
    expect(running(["literature-worker/src/index.ts"]).on).toEqual(["literature-worker"]);
    expect(running(["research-env/lattice_env/cli.py"]).on).toEqual(["research-env"]);
    expect(running(["tools/open-slide-runtime/server.mjs"]).on).toEqual(["vitest", "lint-build", "open-slide-runtime"]);
    expect(running(["scripts/synara-runtime.json"]).on).toEqual(["vitest", "lint-build", "synara-pin"]);
  });

  // Intent: the slide runtime serves the app's selection shape, so a change to it runs that job.
  it("checks the slide runtime when the selection shape it serves changes", () => {
    expect(running(["src/lib/selection-shape/shape.ts"]).on).toContain("open-slide-runtime");
  });

  // Intent: a pull request that moves only the Synara pin and documentation
  // runs the four tests about the pin; with any other file, every test.
  it("runs only the pin's tests for a Synara pin move with documentation", () => {
    const pin = "scripts/synara-runtime.json";
    expect(running([pin, "docs/synara-fork-ledger.md"])).toEqual({
      on: ["vitest", "lint-build", "synara-pin"],
      files: ["scripts/check-synara-upgrade.test.mjs", "scripts/lib/node-runtime.test.mjs", "src/settings/acknowledgements-settings.test.tsx", "src/settings/third-party-notices.test.ts"],
      docsOnly: false,
    });
    // An empty list is the whole suite.
    for (const other of ["src/App.tsx", "THIRD_PARTY_NOTICES.md", "src-tauri/src/lib.rs", "gpui/crates/lattice-gpui/src/main.rs"]) {
      expect(running([pin, other]).files, other).toEqual([]);
    }
  });

  it("counts THIRD_PARTY_NOTICES.md and docs/performance.md as inputs, not documentation", () => {
    expect(running(["THIRD_PARTY_NOTICES.md"]).on).toEqual(["vitest", "lint-build", "gpui"]);
    expect(running(["docs/performance.md"]).on).toEqual(["lint-build"]);
  });

  it("runs a workflow's every job when it changes, and everything for the shared pieces", () => {
    expect(running([".github/workflows/gpui.yml"]).on).toEqual(["gpui"]);
    expect(running([".github/workflows/ci.yml"]).on).toEqual(JOBS.filter((job) => job !== "gpui"));
    expect(running([".github/actions/setup-pnpm/action.yml"]).on).toEqual(JOBS);
    // The selector alone runs its own tests; with any other file, everything.
    for (const file of ["scripts/ci-tier.mjs", "scripts/ci-event.mjs", "scripts/ci-compile-inputs.mjs", "scripts/ci-local.mjs", "scripts/ci-local-select.mjs", "scripts/gpui-e2e-modules.mjs", "scripts/windows-e2e-tier.mjs", "scripts/linux-gpui-e2e-tier.mjs"]) {
      const tier = ciTier([file, "scripts/ci-tier.test.mjs", "docs/agent-validation.md"], { scan });
      expect(JOBS.filter((job) => tier.jobs[job]), file).toEqual(["vitest", "lint-build"]);
      expect(tier.vitestFiles, file).toContain("scripts/windows-e2e-tier.test.mjs");
    }
    const reads = ciTier(["scripts/ci-tier.mjs", "docs/spec.md"], { scan: { ...scan, testReads: [{ read: "docs/spec.md", test: "src/spec.test.ts" }] } });
    expect(reads.vitestFiles).toContain("src/spec.test.ts");
    for (const other of ["gpui/crates/lattice-gpui/src/shell.rs", "src/App.tsx", "scripts/inapp-lock", "src-tauri/src/lib.rs"]) {
      expect(running(["scripts/ci-local-select.mjs", other]).on, other).toEqual(JOBS);
    }
    expect(ciTier(["README.md"], { full: true, scan }).jobs).toEqual(Object.fromEntries(JOBS.map((job) => [job, true])));
  });

  it("lists every test that imports a CI-selection script as its own", () => {
    const scripts = path.resolve(import.meta.dirname);
    const imports = (file, seen = new Set()) => {
      if (seen.has(file) || !existsSync(file)) return seen;
      seen.add(file);
      for (const [, spec] of readFileSync(file, "utf8").matchAll(/(?:from|import\(?)\s*["'](\.{1,2}\/[^"']+)["']/g)) imports(path.resolve(path.dirname(file), spec), seen);
      return seen;
    };
    const control = [...CI_CONTROL].map((file) => path.resolve(scripts, "..", file));
    const reaching = readdirSync(scripts)
      .filter((name) => /\.test\.(mjs|ts)$/.test(name))
      .filter((name) => [...imports(path.join(scripts, name))].some((file) => control.includes(file)))
      .map((name) => "scripts/" + name);
    expect(reaching.sort()).toEqual([...CI_CONTROL_TESTS].sort());
    // selectorListsEdited reads the lists line by line.
    const source = readFileSync(path.join(scripts, "ci-tier.mjs"), "utf8");
    for (const name of ["CI_CONTROL_TESTS", "CI_CONTROL", "DOCS"]) expect(source, name).toMatch(new RegExp(`^(export )?const ${name} = .*;$`, "m"));
    expect(JOBS.filter((job) => ciTier(["scripts/ci-tier.mjs"], { scan, selector: false }).jobs[job])).toEqual(JOBS);
  });

  it("takes only the verdict's tests for a known-failures edit no macOS run can show", () => {
    const file = "scripts/gpui-e2e-known-failures.json";
    const inert = ciTier([file], { scan, inertKnown: true });
    expect(JOBS.filter((job) => inert.jobs[job])).toEqual(["vitest"]);
    expect(inert.vitestFiles).toEqual(["scripts/gpui-e2e-verdict.test.mjs"]);
    expect(ciTier([file], { scan: { ...scan, testReads: [{ test: "scripts/reads-known.test.mjs", read: file }] }, inertKnown: true }).vitestFiles).toEqual(["scripts/gpui-e2e-verdict.test.mjs", "scripts/reads-known.test.mjs"]);
    expect(inert.gpuiFiles).toEqual([file]);
    expect(ciTier([file], { scan }).jobs.gpui).toBe(true);
    expect(ciTier([file, "gpui/crates/lattice-gpui/src/main.rs"], { scan, inertKnown: true }).jobs.gpui).toBe(true);

    const list = (...steps) => JSON.stringify({ steps: steps.map(([step, platforms, tier]) => ({ step, platforms, reason: "r", followup: "LEO-14", ...(tier && { tier }) })) });
    const before = list(["a", ["macos", "linux"]], ["b", ["macos"], "flaky"], ["c", ["windows"]]);
    expect(macosExcusesKept(before, list(["a", ["macos", "linux"]], ["c", ["windows"]]))).toBe(true);
    expect(macosExcusesKept(before, list(["a", ["macos"]], ["b", ["macos"], "flaky"], ["c", ["windows", "linux"]], ["d", ["linux"]]))).toBe(true);
    expect(macosExcusesKept(before, list(["a", ["macos", "linux"]], ["b", ["macos"], "flaky"], ["c", ["windows", "macos"]]))).toBe(false);
    expect(macosExcusesKept(before, list(["a", ["macos", "linux"]], ["b", ["macos"]], ["c", ["windows"]]))).toBe(false);
    expect(macosExcusesKept(before, list(["a", ["macos", "linux"]], ["b", ["macos"], "flaky"], ["e", ["macos"]]))).toBe(false);
    expect(knownFailuresInert("HEAD", [file])).toBe(true);
    expect(knownFailuresInert("HEAD", ["src/App.tsx"])).toBe(false);
    expect(knownFailuresInert("no-such-ref", [file])).toBe(false);
  });

  it("reads the CI: full trailer and the ci:full label", () => {
    expect(wantsFull("fix: x\n\nCI: full\n")).toBe(true);
    expect(wantsFull("fix: CI: full is mentioned in prose")).toBe(false);
    expect(wantsFull("fix: x", ["ci:full"])).toBe(true);
  });

  it("takes a CI-local trailer only for the tree it names", () => {
    const tree = "0123456789abcdef0123456789abcdef01234567";
    expect(localMacosPass("fix: x\n\nCI-local: macos 0123456789ab\n", tree)).toBe(true);
    expect(localMacosPass("fix: x\n\nCI-local: macos fedcba987654\n", tree)).toBe(false);
    expect(localMacosPass("fix: x", tree)).toBe(false);
  });

  it("honours a CI-local trailer on a branch's dispatch only, never on a tag or a full run", () => {
    expect(trailerHonoured({ full: false, ref: "refs/heads/capy/topic" })).toBe(true);
    expect(trailerHonoured({ full: false, ref: "refs/tags/v0.19.3" })).toBe(false);
    expect(trailerHonoured({ full: true, ref: "refs/heads/capy/topic" })).toBe(false);
  });

  it("runs only one platform's Rust and GPUI jobs, in full, for a platform dispatch", () => {
    const outputs = (platform) => {
      const file = path.join(mkdtempSync(path.join(tmpdir(), "ci-tier-")), "out");
      // INPUT_BASE: an all-platform dispatch diffs against origin/main's merge
      // base otherwise, and CI's test job checks out one commit with no origin/main.
      const env = { PATH: process.env.PATH, HOME: process.env.HOME, GITHUB_EVENT_NAME: "workflow_dispatch", GITHUB_REF: "refs/heads/capy/topic", GITHUB_OUTPUT: file, INPUT_PLATFORM: platform, INPUT_BASE: "HEAD" };
      execFileSync(process.execPath, [path.join(repo, "scripts/ci-tier.mjs"), "--github"], { cwd: repo, env, stdio: "ignore" });
      return Object.fromEntries(readFileSync(file, "utf8").trim().split("\n").map((line) => line.split(/=(.*)/s).slice(0, 2)));
    };
    const windows = outputs("windows");
    expect(JOBS.filter((job) => windows[job] === "true")).toEqual(["rust", "gpui"]);
    expect(windows).toMatchObject({ full: "true", macos: "false", linux: "false", windows: "true", "all-platforms": "false", "windows-e2e": "full", "macos-local-rust": "false", "macos-local-gpui": "false" });
    expect(outputs("")).toMatchObject({ macos: "true", linux: "true", windows: "true", "all-platforms": "true", "gpui-linux": "true" });
  });

  // Intent: the release's checks run on main before the tag, so a tag push
  // starts neither workflow again.
  it("runs ci.yml and gpui.yml for ready pull requests, pushes to main and dispatches, never for a tag", () => {
    for (const file of ["ci.yml", "gpui.yml"]) {
      const text = readFileSync(path.join(repo, ".github/workflows", file), "utf8");
      const lines = text.slice(text.indexOf("\non:\n") + 5).split("\n");
      const on = lines.slice(0, lines.findIndex((line) => /^\S/.test(line)));
      expect(on.filter((line) => /^ {2}\S/.test(line)), file).toEqual(["  pull_request:", "  push:", "  workflow_dispatch:"]);
      // A draft is told apart by the tier script, so `converted_to_draft` is not a type.
      expect(text, file).toMatch(/\n {2}pull_request:\n {4}types: \[opened, synchronize, reopened, ready_for_review\]\n {2}push:/);
      expect(text, file).toMatch(/\n {2}push:\n {4}branches: \[main\]\n {2}workflow_dispatch:/);
      expect(text, file).toMatch(/\n {6}platform:\n[\s\S]*?options: \[all, macos, linux, windows\]/);
    }
  });

  // Intent: a native pull request gets a compile and clippy check and no e2e,
  // and no test but the two generated-file drift checks, which a design or code
  // theme change must not reach main without.
  it("runs only gpui.yml's drift checks and check jobs for a pull request", () => {
    const text = readFileSync(path.join(repo, ".github/workflows/gpui.yml"), "utf8");
    const jobs = text.slice(text.indexOf("\njobs:\n")).split(/\n(?= {2}[a-z-]+:\n)/).slice(1);
    expect(jobs.map((block) => block.match(/^ {2}([a-z-]+):/)[1])).toEqual(expect.arrayContaining(["check", "check-macos"]));
    for (const block of jobs) {
      const name = block.match(/^ {2}([a-z-]+):/)[1];
      const ifLine = block.match(/\n {4}if: (.*)/)?.[1] ?? "";
      if (name === "changes") continue;
      if (name === "tokens") {
        expect(ifLine, name).toContain("github.event_name == 'pull_request'");
        expect(ifLine, name).toContain("needs.changes.outputs.tokens != 'false'");
        expect(block, name).toContain("run: script/check-tokens");
      } else if (name === "code-themes") {
        expect(ifLine, name).toContain("github.event_name == 'pull_request' && needs.changes.outputs.code-themes != 'false'");
        expect(block, name).toContain("run: node design-system/code-themes.mjs --check");
      } else if (name === "check" || name === "check-macos") {
        expect(ifLine, name).toContain("github.event_name == 'pull_request'");
        // Intent: a pull request that changes nothing the compiler reads
        // skips both; macOS also compiles the code the e2e's feature adds.
        expect(ifLine, name).toContain("needs.changes.outputs.gpui-compile != 'false'");
        const features = name === "check-macos" ? " --features lattice-gpui/offscreen-shots" : "";
        expect(block, name).toContain(`cargo clippy --release --workspace --all-targets --locked${features} -- -D warnings`);
        expect(block, name).not.toMatch(/cargo (test|build)|script\/e2e|scenario/);
        expect(block, name).toContain(name === "check" ? "runs-on: windows-latest" : "runs-on: macos-latest");
      } else expect(ifLine, name).toContain("github.event_name != 'pull_request'");
    }
  });

  it("keeps the benchmark and research jobs and every e2e run off pull requests", () => {
    const text = readFileSync(path.join(repo, ".github/workflows/ci.yml"), "utf8");
    for (const job of ["bench-page", "perf-bench-shard", "perf-bench", "perf-bench-webkit-shard", "perf-bench-webkit", "research-env"]) {
      const block = text.match(new RegExp(`\\n {2}${job}:\\n([\\s\\S]*?)\\n {4}runs-on`))?.[1] ?? "";
      expect(block, job).toContain("github.event_name != 'pull_request'");
    }
  });

  it("tells a draft pull request, a pull request and a push to main apart", () => {
    expect(eventKind({ event: "pull_request", ref: "refs/pull/7/merge", draft: true })).toBe("draft");
    expect(eventKind({ event: "pull_request", ref: "refs/pull/7/merge" })).toBe("pull");
    expect(eventKind({ event: "push", ref: "refs/heads/main" })).toBe("main");
    expect(eventKind({ event: "push", ref: "refs/tags/v0.20.0" })).toBe("other");
    expect(eventKind({ event: "workflow_dispatch", ref: "refs/heads/main" })).toBe("other");
  });

  it("gives the macOS e2e the smoke flow and the modules the diff picks, or the whole scenario", () => {
    expect(macosE2eOnly({ full: true, modules: [] })).toBe("");
    expect(macosE2eOnly({ full: false, modules: ["palette", "pdf_tab_menu"] })).toBe("palette,pdf_tab_menu");
    expect(macosE2eOnly({ full: false, modules: [] })).toBe("smoke");
    expect(macosE2eOnly(null)).toBe("smoke");
  });

  it("ignores a CI-local trailer on a push to main, which builds to save the compile cache", () => {
    expect(trailerHonoured({ full: false, ref: "refs/heads/main", mainPush: true })).toBe(false);
    expect(trailerHonoured({ full: false, ref: "refs/pull/7/merge" })).toBe(true);
  });

  it("skips the WebKit benchmark on a push to main that does not touch its tooling, and runs it for a tag", () => {
    expect(webkitSkip({ full: false, ref: "refs/heads/main", cover: null, covered: false, needsWebkit: false })).toBe(true);
    expect(webkitSkip({ full: false, ref: "refs/heads/main", cover: null, covered: false, needsWebkit: true })).toBe(false);
    expect(webkitSkip({ full: false, ref: "refs/tags/v0.20.0", cover: null, covered: false, needsWebkit: false })).toBe(false);
    expect(webkitSkip({ full: true, ref: "refs/pull/7/merge", cover: null, covered: false, needsWebkit: false })).toBe(false);
  });

  describe("--github on workflow events", () => {
    const outputs = (event, ref, payload, extra = {}) => {
      const dir = mkdtempSync(path.join(tmpdir(), "ci-tier-"));
      const out = path.join(dir, "out");
      const eventPath = path.join(dir, "event.json");
      writeFileSync(eventPath, JSON.stringify(payload));
      // INPUT_BASE: CI's test job checks out one commit with no origin/main.
      const env = { PATH: process.env.PATH, HOME: process.env.HOME, GITHUB_EVENT_NAME: event, GITHUB_REF: ref, GITHUB_OUTPUT: out, GITHUB_EVENT_PATH: eventPath, ...extra };
      execFileSync(process.execPath, [path.join(repo, "scripts/ci-tier.mjs"), "--github"], { cwd: repo, env, stdio: "ignore" });
      return Object.fromEntries(readFileSync(out, "utf8").trim().split("\n").map((line) => line.split(/=(.*)/s).slice(0, 2)));
    };

    it("runs nothing for a draft pull request", () => {
      const draft = outputs("pull_request", "refs/pull/7/merge", { pull_request: { draft: true, labels: [{ name: "ci:full" }] } });
      expect(JOBS.filter((job) => draft[job] !== "false")).toEqual([]);
      expect(draft).toMatchObject({ tokens: "false", "code-themes": "false", "gpui-compile": "false" });
      expect(draft).toMatchObject({ e2e: "false", "gpui-linux": "false", "macos-local-gpui": "false" });
    });

    it("keeps GPUI's Linux job off a pull request that changes no GPUI input", () => {
      const pull = outputs("pull_request", "refs/pull/7/merge", { pull_request: { draft: false, labels: [] } }, { INPUT_BASE: "HEAD" });
      expect(pull).toMatchObject({ "gpui-linux": "false", e2e: "true", full: "false", gpui: "false", "gpui-compile": "false" });
    });

    it("runs every job, the whole macOS scenario included, for a pull request labelled ci:full", () => {
      const pull = outputs("pull_request", "refs/pull/7/merge", { pull_request: { draft: false, labels: [{ name: "ci:full" }] } });
      expect(JOBS.filter((job) => pull[job] !== "true")).toEqual([]);
      expect(pull).toMatchObject({ full: "true", "macos-e2e-only": "", "gpui-linux": "false" });
    });

    // Intent: the release dispatches ci.yml on main in place of the tag's run,
    // so that dispatch covers the research environment, the benchmarks and
    // every other job a tag ran.
    it("runs every job, the WebKit benchmark included, for a dispatch on main", () => {
      const main = outputs("workflow_dispatch", "refs/heads/main", {});
      expect(JOBS.filter((job) => main[job] !== "true")).toEqual([]);
      expect(main).toMatchObject({ full: "true", "macos-local-rust": "false", "macos-local-webkit": "false" });
    });

    // Intent: a careful change sent to review on a tmp/ branch compiles, lints
    // and unit-tests on GitHub and runs no UI scenario; formal pull requests,
    // main and targeted runs keep their checks.
    it("turns the e2e off for a review dispatch of a tmp/ branch", () => {
      const review = { INPUT_REVIEW: "true", INPUT_PLATFORM: "linux" };
      expect(outputs("workflow_dispatch", "refs/heads/tmp/topic", {}, review)).toMatchObject({ review: "true", e2e: "false", gpui: "true", linux: "true", "gpui-linux": "true", "macos-local-gpui": "false" });
      expect(outputs("workflow_dispatch", "refs/heads/tmp/topic", {}, { INPUT_PLATFORM: "linux" })).toMatchObject({ review: "false", e2e: "true" });
      expect(trailerHonoured({ full: false, ref: "refs/heads/tmp/topic", review: true })).toBe(false);
    });

    // Intent: a tmp/ review branch stops running the benchmarks, while a change
    // to speed can still have them measured there by dispatching without review.
    it("leaves the benchmarks out of a review dispatch and keeps them for any other", () => {
      const run = (ref, extra) => outputs("workflow_dispatch", ref, {}, { INPUT_BASE: "HEAD", ...extra });
      expect(run("refs/heads/tmp/topic", { INPUT_REVIEW: "true" })).toMatchObject({ "perf-bench": "false", vitest: "true", "lint-build": "true", rust: "true" });
      expect(run("refs/heads/tmp/topic", { INPUT_REVIEW: "false" })).toMatchObject({ "perf-bench": "true" });
    });

    // Intent: only a tmp/ branch's dispatch that asks for no other check may
    // leave the e2e out. Every combination of what reviewRun reads.
    it("takes a review run for exactly one kind of run, over every combination", () => {
      const tmp = ["refs/heads/tmp/topic", "refs/heads/tmp/a/b"];
      const refs = [...tmp, "refs/heads/main", "refs/heads/inf/topic", "refs/heads/tmpfix", "refs/heads/inf/tmp/topic", "refs/tags/tmp/v1", "refs/pull/7/merge"];
      let taken = 0;
      for (const event of ["pull_request", "push", "workflow_dispatch"])
        for (const ref of refs)
          for (const INPUT_REVIEW of [undefined, "", "false", "true"])
            for (const INPUT_ONLY of ["", "palette"])
              for (const INPUT_FULL of ["false", "true"])
                for (const message of ["fix: x", "fix: x\n\nCI: full\n"]) {
                  const run = () => reviewRun({ event, ref, message, env: { INPUT_REVIEW, INPUT_ONLY, INPUT_FULL } });
                  const what = JSON.stringify({ event, ref, INPUT_REVIEW, INPUT_ONLY, INPUT_FULL, message });
                  if (event !== "workflow_dispatch" || INPUT_REVIEW !== "true") expect(run(), what).toBe(false);
                  else if (tmp.includes(ref) && INPUT_ONLY === "" && INPUT_FULL === "false" && message === "fix: x") {
                    expect(run(), what).toBe(true);
                    taken += 1;
                  } else expect(run, what).toThrow(/^ci-tier: review/);
                }
      expect(taken).toBe(tmp.length);
    });

    // Intent: a dispatch that names tests queues no other check, so a broken
    // copy of the code takes one runner for each kind of test it names.
    it("turns every job off for named tests, bar the Rust job of one platform", () => {
      const run = (extra) => outputs("workflow_dispatch", "refs/heads/tmp/topic", {}, extra);
      const on = (result) => JOBS.filter((job) => result[job] === "true");
      expect(on(run({ INPUT_VITEST: "src/App.test.tsx" }))).toEqual([]);
      const rust = run({ INPUT_CARGO_TESTS: "latex", INPUT_REVIEW: "true" });
      expect(on(rust)).toEqual(["rust"]);
      expect(rust).toMatchObject({ linux: "true", macos: "false", windows: "false", e2e: "false", "gpui-linux": "false" });
      expect(run({ INPUT_CARGO_TESTS: "latex", INPUT_PLATFORM: "windows" })).toMatchObject({ rust: "true", gpui: "false", linux: "false", windows: "true" });
    });

    it("builds and unit-tests Rust and GPUI on a push to main without any e2e", () => {
      const head = execFileSync("git", ["rev-parse", "HEAD"], { cwd: repo, encoding: "utf8" }).trim();
      const main = outputs("push", "refs/heads/main", { before: head });
      expect(main).toMatchObject({ rust: "true", gpui: "true", e2e: "false", "gpui-linux": "false", "macos-local-webkit": "true", "macos-local-gpui": "false", "macos-local-rust": "false", full: "false" });
    });
  });
});
