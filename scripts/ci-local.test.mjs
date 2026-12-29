// @vitest-environment node
import { spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { describe, expect, it, vi } from "vitest";
import { CHUNKED_BUILD, checksMainItself, docsStages, holderRunsE2e, holdingInappLock, localStages, markdownOnly } from "./ci-local.mjs";
import { CHUNKS } from "./gpui-main-baseline.mjs";
import { ciTier } from "./ci-tier.mjs";
import { gateStages, runStages } from "./gate-changed.mjs";

const repo = path.resolve(import.meta.dirname, "..");
const lock = path.join(repo, "scripts", "inapp-lock");

describe.skipIf(process.platform === "win32")("ci:local", () => {
  it("runs a windowed stage while it holds the in-app lock, and frees it after", () => {
    const dir = mkdtempSync(path.join(tmpdir(), "ci-local-"));
    const env = { ...process.env, INAPP_LOCK_FILE: path.join(dir, "lock") };
    try {
      const stage = holdingInappLock({ name: "gpui-e2e", command: "sh", args: ["-c", '"$1" status; exit 4', "sh", lock], timeout: 1_000 });
      expect(stage.timeout).toBeGreaterThan(1_000);
      const run = spawnSync(stage.command, stage.args, { cwd: repo, env, encoding: "utf8" });
      expect(run.stdout).toMatch(/held by ci:local \S+ gpui-e2e/);
      expect(run.status).toBe(4);
      expect(spawnSync(lock, ["status"], { env, encoding: "utf8" }).stdout).toMatch(/free/);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it("builds beside a live e2e holder only, and waits for any other, a stale or an unreadable one", () => {
    const live = () => [process.pid];
    expect(holderRunsE2e({ kind: "e2e", pid: process.pid, command: "gpui/script/e2e --only smoke out.json" }, live)).toBe(true);
    expect(holderRunsE2e({ kind: "quiet", pid: process.pid, command: "script/e2e --only smoke out.json" }, live)).toBe(false);
    expect(holderRunsE2e({ pid: process.pid, command: "node scripts/gpui-e2e-light.mjs && measure/series.sh" }, live)).toBe(false);
    expect(holderRunsE2e({ pid: process.pid, command: "script/e2e" }, live)).toBe(true);
    expect(holderRunsE2e({ pid: process.pid, command: "gpui/script/e2e --only smoke out.json" }, live)).toBe(true);
    expect(holderRunsE2e({ pid: process.pid, command: "script/e2e-light" }, live)).toBe(false);
    expect(holderRunsE2e({ pid: process.pid }, live)).toBe(false);
    expect(holderRunsE2e({ kind: "e2e", pid: process.pid }, () => [])).toBe(false);
    const gone = spawnSync("sh", ["-c", "echo $$"], { encoding: "utf8" }).stdout.trim();
    expect(holderRunsE2e({ kind: "e2e", pid: Number(gone) }, () => [Number(gone)])).toBe(false);
    expect(holderRunsE2e(null)).toBe(false);
  });

  it("marks the e2e stages as e2e holders and the WebKit benchmark as quiet", () => {
    const kind = (name) => { const args = holdingInappLock({ name, command: "true", timeout: 1 }).args; return args[args.indexOf("--kind") + 1]; };
    expect([kind("gpui-e2e"), kind("webkit-bench")]).toEqual(["e2e", "quiet"]);
  });

  it("runs a rescue only after the stage it rescues failed, and clears that failure when it passes", async () => {
    const stage = (name, ok, extra = {}) => ({ name, why: name, command: "sh", args: ["-c", ok ? "true" : "false"], timeout: 10_000, ...extra });
    expect(await runStages([stage("e2e", true), stage("rescue", false, { rescues: "e2e" })])).toBe(0);
    expect(await runStages([stage("e2e", false), stage("rescue", true, { rescues: "e2e" })])).toBe(0);
    expect(await runStages([stage("e2e", false), stage("rescue", false, { rescues: "e2e" })])).toBe(2);
    expect(await runStages([stage("build", false), stage("e2e", true, { needs: "build" }), stage("rescue", true, { rescues: "e2e" })])).toBe(2);
  });

  it("runs the whole e2e before the main baseline when an ancestor has one, and records it first when none has", () => {
    const dir = mkdtempSync(path.join(tmpdir(), "ci-local-baseline-"));
    const saved = process.env.LATTICE_GPUI_BUILD_DIR;
    process.env.LATTICE_GPUI_BUILD_DIR = dir;
    // CI's test job checks out one commit, with no HEAD~1, so the merge base
    // is a commit made on HEAD here, kept in an object store of the test's own
    // (git's alternates), and HEAD is its ancestor.
    const objects = path.join(dir, "objects");
    mkdirSync(objects);
    const store = path.resolve(repo, spawnSync("git", ["rev-parse", "--git-common-dir"], { cwd: repo, encoding: "utf8" }).stdout.trim(), "objects");
    const commit = spawnSync("git", ["-c", "user.name=t", "-c", "user.email=t@t", "commit-tree", "HEAD^{tree}", "-p", "HEAD", "-m", "merge base"], { cwd: repo, encoding: "utf8", env: { ...process.env, GIT_OBJECT_DIRECTORY: objects, GIT_ALTERNATE_OBJECT_DIRECTORIES: store } });
    const savedAlternates = process.env.GIT_ALTERNATE_OBJECT_DIRECTORIES;
    process.env.GIT_ALTERNATE_OBJECT_DIRECTORIES = objects;
    try {
      const head = commit.stdout.trim();
      const parent = spawnSync("git", ["rev-parse", "HEAD"], { cwd: repo, encoding: "utf8" }).stdout.trim();
      expect(head).toMatch(/^[0-9a-f]{40}$/);
      const files = ["gpui/crates/lattice-gpui/src/main.rs"];
      const order = (options) => localStages(ciTier(files), files, head, { full: true, modules: [] }, options).filter((stage) => ["gpui-main", "gpui-e2e"].includes(stage.name));
      expect(order().map((stage) => [stage.name, stage.rescues])).toEqual([["gpui-main", undefined], ["gpui-e2e", undefined]]);
      // Main's gate and build run outside the in-app lock; only its e2e chunks take it.
      const [main] = order();
      expect(main.locksItself).toBe(true);
      expect(main.args[1]).toContain(`--chunks ${CHUNKS}`);
      // A merge base whose script builds bare runs whole under the lock instead.
      const script = (text) => {
        const file = path.join(dir, "gpui-main-baseline.mjs");
        writeFileSync(file, text);
        return spawnSync("sh", ["-c", `grep -qF '${CHUNKED_BUILD}' "$1"`, "sh", file]).status;
      };
      expect(script(readFileSync(path.join(repo, "scripts", "gpui-main-baseline.mjs"), "utf8"))).toBe(0);
      expect(script('const buildRun = await run("node", ["scripts/gpui-build.mjs"], {}); if (arg === "--chunks") {}')).toBe(1);
      expect(main.args[1]).toContain("--kind e2e -- node scripts/gpui-main-baseline.mjs");
      spawnSync("mkdir", ["-p", path.join(dir, "main-baseline")]);
      // --windowed builds nothing: with no baseline it is blocked and has no command, and
      // with an older one its rescue only judges against the baseline or reports and fails.
      const windowedOptions = { recordBaseline: false };
      const [blocked] = order(windowedOptions);
      expect(blocked.blocked).toMatch(/no main baseline on this Mac/);
      expect(blocked.command).toBeUndefined();
      writeFileSync(path.join(dir, "main-baseline", `known-failures@${parent}.json`), JSON.stringify({ sha: parent, e2e: { failing: [] } }));
      expect(order().map((stage) => [stage.name, stage.rescues])).toEqual([["gpui-e2e", undefined], ["gpui-main", "gpui-e2e"]]);
      expect(order()[1].locksItself).toBe(true);
      const rescue = order(windowedOptions)[1];
      expect(rescue.args[1]).not.toContain("gpui-main-baseline.mjs");
      // The saved verdict is there and the baseline is not: the rescue reports and fails.
      const verdict = path.join(dir, "verdict.json");
      writeFileSync(verdict, "{}");
      const rescueRun = spawnSync("sh", ["-c", rescue.args[1], "sh", path.join(dir, "worktree"), head, verdict, path.join(dir, "no-baseline.json")], { cwd: repo, encoding: "utf8" });
      expect(rescueRun.status).toBe(1);
      expect(rescueRun.stdout).toContain("--windowed builds nothing");
      expect(order()[1].args[1]).toContain("gpui-main-baseline.mjs");
      writeFileSync(path.join(dir, "main-baseline", `known-failures@${head}.json`), JSON.stringify({ sha: head, e2e: { failing: [] } }));
      expect(order().map((stage) => [stage.name, stage.skip ? "skip" : stage.rescues])).toEqual([["gpui-main", "skip"], ["gpui-e2e", undefined]]);
    } finally {
      if (saved === undefined) delete process.env.LATTICE_GPUI_BUILD_DIR;
      else process.env.LATTICE_GPUI_BUILD_DIR = saved;
      if (savedAlternates === undefined) delete process.env.GIT_ALTERNATE_OBJECT_DIRECTORIES;
      else process.env.GIT_ALTERNATE_OBJECT_DIRECTORIES = savedAlternates;
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it("knows a run on main itself by HEAD and the tracked files", () => {
    const dir = mkdtempSync(path.join(tmpdir(), "ci-local-main-"));
    const git = (...args) => spawnSync("git", ["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false", ...args], { cwd: dir, encoding: "utf8" }).stdout.trim();
    try {
      git("init", "-q");
      writeFileSync(path.join(dir, "a"), "1");
      git("add", "a");
      git("commit", "-qm", "main");
      const main = git("rev-parse", "HEAD");
      expect(checksMainItself(main, dir)).toBe(true);
      writeFileSync(path.join(dir, "stray"), "");
      expect(checksMainItself(main, dir)).toBe(true);
      writeFileSync(path.join(dir, "a"), "2");
      expect(checksMainItself(main, dir)).toBe(false);
      git("commit", "-qam", "branch");
      expect(checksMainItself(main, dir)).toBe(false);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it("judges the e2e of main itself by no baseline, its own or an ancestor's", async () => {
    const dir = mkdtempSync(path.join(tmpdir(), "ci-local-release-"));
    const saved = process.env.LATTICE_GPUI_BUILD_DIR;
    process.env.LATTICE_GPUI_BUILD_DIR = dir;
    const log = vi.spyOn(console, "log").mockImplementation(() => {});
    try {
      const rev = (ref) => spawnSync("git", ["rev-parse", ref], { cwd: repo, encoding: "utf8" }).stdout.trim();
      const head = rev("HEAD");
      mkdirSync(path.join(dir, "main-baseline"));
      const record = (sha) => writeFileSync(path.join(dir, "main-baseline", `known-failures@${sha}.json`), JSON.stringify({ sha, e2e: { failing: ["a step the release broke"] } }));
      const files = ["gpui/crates/lattice-gpui/src/main.rs"];
      const run = async () => {
        const stages = localStages(ciTier(files), files, head, { full: true, modules: [] }, { mainItself: true }).filter((stage) => ["gpui-main", "gpui-e2e"].includes(stage.name));
        expect(stages.map((stage) => stage.name)).toEqual(["gpui-e2e"]);
        await stages[0].before();
        expect(stages[0].env.LATTICE_E2E_BASELINE).toBe("");
        expect(stages[0].env.LATTICE_E2E_VERDICT_OUT).toBeUndefined();
      };
      await run();
      record(head);
      // CI's checkout holds one commit, so there is no parent to record there.
      const parent = rev("HEAD~1");
      if (/^[0-9a-f]{40}$/.test(parent)) record(parent);
      await run();
    } finally {
      log.mockRestore();
      if (saved === undefined) delete process.env.LATTICE_GPUI_BUILD_DIR;
      else process.env.LATTICE_GPUI_BUILD_DIR = saved;
      rmSync(dir, { recursive: true, force: true });
    }
  });

  // docs/release-process.md: the gate on main runs lint, typecheck, unit tests
  // and the full release build, where nothing differs from main.
  it("runs every stage and the whole suite under --full with no changed file", () => {
    const head = spawnSync("git", ["rev-parse", "HEAD"], { cwd: repo, encoding: "utf8" }).stdout.trim();
    // Every job on both sides, so only the stage selection differs.
    const stages = (full) => localStages(ciTier([], { full: true }), [], head, { full: true, modules: [] }, { mainItself: true, full });
    const run = stages(true);
    // cargo-xwin is the machine's to install, not the change's.
    expect(run.filter((stage) => stage.skip && stage.name !== "gpui-windows").map((stage) => stage.name)).toEqual([]);
    expect(run.map((stage) => stage.name)).toEqual(expect.arrayContaining(["lint", "typecheck", "vitest", "bundle", "cargo-test", "gpui-build", "gpui-test", "gpui-e2e"]));
    expect(run.find((stage) => stage.name === "vitest").args).toEqual(["exec", "vitest", "run"]);
    expect(run.find((stage) => stage.name === "cargo-test").args).not.toContain("--package");
    expect(stages(false).find((stage) => stage.name === "bundle").skip).toBeTruthy();
  });

  it("reruns the scripts tests near a change in a one-commit copy, as CI's test job checks out a tag", () => {
    const shallow = (files) => gateStages(files).find((stage) => stage.name === "shallow");
    const scripts = shallow(["scripts/ci-tier.mjs"]);
    expect(scripts.args.slice(0, 1)).toEqual(["scripts/shallow-tests.mjs"]);
    expect(scripts.args).toContain("scripts/ci-tier.test.mjs");
    expect(scripts.args.slice(1).every((file) => file.startsWith("scripts/"))).toBe(true);
    expect(shallow(["src/components/ui/popup-motion.ts"]).skip).toBeTruthy();
  });

  it("checks the GPUI workspace's formatting once when both the gate and the GPUI stages would", () => {
    const head = spawnSync("git", ["rev-parse", "HEAD"], { cwd: repo, encoding: "utf8" }).stdout.trim();
    const fmt = (files) => localStages(ciTier(files), files, head, { full: false, modules: [], why: {}, fullBecause: [] }).filter((stage) => stage.name === "gpui-fmt");
    const rust = "gpui/crates/lattice-gpui/src/settings/mcp_host_pane.rs";
    // GPUI Rust with web code (the gate's and the GPUI stages' both), GPUI Rust
    // alone (the GPUI stages'), and a web file the GPUI app builds an island from.
    for (const files of [[rust, "src/app/notify.ts"], [rust], ["src/app/notify.ts"]]) {
      const stages = fmt(files);
      expect(stages, files.join(", ")).toHaveLength(1);
      expect(stages[0].skip, files.join(", ")).toBeUndefined();
    }
  });

  it("checks documentation links for a Markdown-only change, which CI's tier gives no job", () => {
    const head = spawnSync("git", ["rev-parse", "HEAD"], { cwd: repo, encoding: "utf8" }).stdout.trim();
    const run = (files) => localStages(ciTier(files), files, head).filter((stage) => stage.name === "doc-links" && !stage.skip);
    expect(run(["README.md"])).toHaveLength(1);
    expect(run(["docs/README.md", "gpui/README.md"])).toHaveLength(1);
    expect(run(["scripts/ci-tier.mjs"])).toHaveLength(0);
    expect(docsStages(["CONTRIBUTING.md"], head).stages.some((stage) => stage.name === "doc-links" && !stage.skip)).toBe(true);
  });

  it("lists the link check under --plan, and runs it otherwise, when CI skips every job", async () => {
    const lines = [];
    const log = vi.spyOn(console, "log").mockImplementation((line) => lines.push(String(line)));
    const run = vi.fn(async () => 0);
    try {
      expect(await markdownOnly(["README.md"], true, run)).toBe(0);
      expect(run).not.toHaveBeenCalled();
      expect(lines.some((line) => line.startsWith("  doc-links") && line.includes("relative links"))).toBe(true);
      expect(await markdownOnly(["README.md"], false, run)).toBe(0);
      expect(run.mock.calls.map(([stages]) => stages.map((stage) => stage.name))).toEqual([["doc-links"]]);
      expect(await markdownOnly(["scripts/ci-tier.mjs"], false, run)).toBe(0);
      expect(run).toHaveBeenCalledTimes(1);
      expect(await markdownOnly(["README.md"], false, async () => 1)).toBe(1);
    } finally {
      log.mockRestore();
    }
  });

  it("runs the docs-only profile without a stage that opens a window, and builds", () => {
    const head = spawnSync("git", ["rev-parse", "HEAD"], { cwd: repo, encoding: "utf8" }).stdout.trim();
    const names = (files) => docsStages(files, head).stages.filter((stage) => !stage.skip).map((stage) => stage.name);
    for (const files of [["docs/agent-validation.md"], ["src/release-notes/0.20.0.json", "src/locales/zh-CN/messages.po"], ["gpui/crates/lattice-i18n/locales/zh-CN/app.po"]]) {
      const run = names(files);
      for (const windowed of ["gpui-e2e", "gpui-main", "webkit-bench"]) expect(run, files.join(", ")).not.toContain(windowed);
      expect(run.some((name) => name === "build" || name === "bundle"), files.join(", ")).toBe(true);
    }
    expect(names(["gpui/crates/lattice-i18n/locales/zh-CN/app.po"])).toEqual(expect.arrayContaining(["gpui-build", "gpui-test"]));
  });
});
