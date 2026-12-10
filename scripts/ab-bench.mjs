#!/usr/bin/env node
/**
 * Black-box A/B benchmark: Lattice A (the classic v0.16.19 build) against
 * Lattice B (the native Mac build), both driven from outside the way a person
 * would drive them. docs/ab-benchmark.md is the playbook; this header is the
 * command list.
 *
 *   node scripts/ab-bench.mjs sizes   [--a v0.16.19] [--b latest] [--a-prefix Lattice] [--b-prefix Lattice-native]
 *                                     [--a-local DIR] [--b-local DIR] [--dir DIR] [--out FILE]
 *   node scripts/ab-bench.mjs fixture --dir EMPTY_DIR
 *   node scripts/ab-bench.mjs run     --a-app PATH --b-app PATH --fixture DIR --out DIR
 *                                     [--runs 8] [--scenario FILE] [--lab-user latticeab]
 *                                     [--screen-device N] [--no-purge] [--updates-disabled] [--keep-raw] [--light]
 *   node scripts/ab-bench.mjs schedule [--runs 8]
 *   node scripts/ab-bench.mjs compare RESULT_1.json RESULT_2.json   (the 10% repeat check)
 *   node scripts/ab-bench.mjs table   RESULT.json [SIZES.json]      (Markdown table)
 *
 * `sizes` needs the network and `gh`, or a local folder of gpui-bundle output
 * (the same Lattice-native_* file names) for an unreleased build.
 * `run` launches the two apps. Without --light it refuses to start anywhere but the
 * isolated lab account (see preflight) and needs screen and keystroke grants. --light
 * runs in the current account with no grants (launch to first window from the window
 * list, memory, idle CPU) and deletes that account's Lattice data. Both apps carry one
 * bundle identifier, so only one runs at a time.
 */
import { execFileSync, spawn, spawnSync } from "node:child_process";
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { outputPaths } from "./lib/build-root.mjs";
import { listScreenDevice, readRecording, screenInput, startRecorder } from "./ab-bench/recording.mjs";
import { appProcesses, cpuPercent, pidSet, repeatsAgree, schedule, summarize, totalRssMb, visualEvents, webkitServicePids } from "./ab-bench/stats.mjs";

const REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

const REPO = "lattice-writer/lattice";
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const sh = (cmd, args, options = {}) => execFileSync(cmd, args, { encoding: "utf8", ...options });

function parseArgs(argv) {
  const positional = [];
  const flags = {};
  for (let i = 0; i < argv.length; i += 1) {
    if (!argv[i].startsWith("--")) positional.push(argv[i]);
    else if (argv[i + 1] === undefined || argv[i + 1].startsWith("--")) flags[argv[i].slice(2)] = true;
    else flags[argv[i].slice(2)] = argv[(i += 1)];
  }
  return { positional, flags };
}

/* ------------------------------------------------------------------ sizes */

function folderBytes(dir) {
  // du counts allocated blocks, which is what Finder's Get Info reports as "on disk".
  return Number(sh("du", ["-sk", dir]).split(/\s+/)[0]) * 1024;
}

// `prefix` picks the asset family: a release carries both the classic app
// ("Lattice_<v>_aarch64...") and the native app ("Lattice-native_<v>_aarch64...").
// `local` is a folder of gpui-bundle output, for a build that is not released yet.
function sizesFor(tag, dir, prefix, local) {
  const target = local ?? path.join(dir, tag, prefix);
  if (local && !existsSync(local)) throw new Error(`${local} does not exist`);
  mkdirSync(target, { recursive: true });
  const have = (suffix) => readdirSync(target).find((name) => name.startsWith(`${prefix}_`) && name.endsWith(suffix));
  if (!local && (!have("_aarch64.dmg") || !have("_aarch64.app.tar.gz"))) {
    const args = ["release", "download", tag, "-R", REPO, "--dir", target, "--clobber", "-p", `${prefix}_*_aarch64.dmg`, "-p", `${prefix}_*_aarch64.app.tar.gz`];
    sh("gh", args, { stdio: "inherit" });
  }
  if (!have("_aarch64.dmg") || !have("_aarch64.app.tar.gz")) throw new Error(`${target} lacks ${prefix}_*_aarch64.dmg or .app.tar.gz`);
  const dmg = path.join(target, have("_aarch64.dmg"));
  const archive = path.join(target, have("_aarch64.app.tar.gz"));
  const unpacked = path.join(path.join(dir, tag, prefix), "unpacked");
  rmSync(unpacked, { recursive: true, force: true });
  mkdirSync(unpacked, { recursive: true });
  sh("tar", ["-xzf", archive, "-C", unpacked]);
  const app = readdirSync(unpacked).find((name) => name.endsWith(".app"));
  return {
    tag,
    prefix,
    version: sh("/usr/libexec/PlistBuddy", ["-c", "Print :CFBundleShortVersionString", path.join(unpacked, app, "Contents/Info.plist")]).trim(),
    installedMiB: folderBytes(path.join(unpacked, app)) / 1048576,
    dmgMB: statSync(dmg).size / 1e6,
    updateMB: statSync(archive).size / 1e6,
    local: Boolean(local),
    files: { dmg: path.basename(dmg), archive: path.basename(archive) },
  };
}

function resolveTag(tag) {
  return tag === "latest" ? JSON.parse(sh("gh", ["release", "view", "-R", REPO, "--json", "tagName"])).tagName : tag;
}

/* -------------------------------------------------------------- preflight */

const plistValue = (app, key) => sh("/usr/libexec/PlistBuddy", ["-c", `Print :${key}`, path.join(app, "Contents/Info.plist")]).trim();

function preflight(opts) {
  const problems = [];
  const user = os.userInfo().username;
  if (!opts.light && user !== opts.labUser) problems.push(`must run as the isolated account "${opts.labUser}", not "${user}": it records that account's console screen, can cut only that account off from the update feed, and kills any TeX or WebKit process the account owns`);
  for (const [name, app] of [["A", opts.aApp], ["B", opts.bApp]]) {
    if (!app || !existsSync(path.join(app, "Contents/Info.plist"))) problems.push(`app ${name} is not an .app bundle: ${app}`);
  }
  if (problems.length === 0) {
    const [idA, idB] = [plistValue(opts.aApp, "CFBundleIdentifier"), plistValue(opts.bApp, "CFBundleIdentifier")];
    if (idA !== idB) problems.push(`bundle identifiers differ (${idA} vs ${idB}); the A/B contract is one identifier`);
    opts.bundleId = idA;
  }
  if (!/AC Power/.test(sh("pmset", ["-g", "batt"]))) problems.push("not on AC power");
  if (!opts.updatesDisabled && !opts.light) {
    const online = spawnSync("/usr/bin/nc", ["-z", "-G", "3", "github.com", "443"]).status === 0;
    if (online) problems.push("network is up and --updates-disabled was not given: 0.16.19 would update itself to the native build");
  }
  if (!opts.light && !opts.noPurge && spawnSync("sudo", ["-n", "purge"]).status !== 0) problems.push("sudo -n purge fails; cold starts need it (or pass --no-purge and say so in the results)");
  if (!opts.light && spawnSync("ffmpeg", ["-version"]).status !== 0) problems.push("ffmpeg not found");
  // The first System Events request makes macOS ask for Automation consent now, not in the middle of a run.
  if (!opts.light && spawnSync("osascript", ["-e", 'tell application "System Events" to get name of first process'], { timeout: 30_000 }).status !== 0) {
    problems.push("System Events refused or did not answer: grant Automation, Accessibility and Screen Recording to the app that starts the run");
  }
  // Creating the folder and writing a probe now raises any volume-access prompt before the run starts.
  try {
    mkdirSync(opts.out, { recursive: true });
    writeFileSync(path.join(opts.out, ".probe"), "ok");
  } catch (error) {
    problems.push(`cannot write --out ${opts.out}: ${error.message}`);
  }
  for (const file of opts.light ? ["main.tex", "large.md", "big.pdf"] : ["main.pdf", "main.tex", "large.md", "big.pdf"]) {
    if (!existsSync(path.join(opts.fixture, file))) problems.push(`fixture lacks ${file} (make it with: node scripts/ab-bench.mjs fixture --dir DIR)`);
  }
  const running = sh("ps", ["-axo", "comm="]);
  for (const app of [opts.aApp, opts.bApp]) if (app && running.includes(`${app}/Contents/MacOS`)) problems.push(`${app} is already running`);
  if (problems.length) {
    console.error(`refusing to run:\n- ${problems.join("\n- ")}`);
    process.exit(2);
  }
}

/* ---------------------------------------------------------------- driving */

// One AppleScript, so ⌘S lands right after the edit: both apps autosave 1.2 s after
// a change and build, and a separate later ⌘S would race that second build.
const EDIT_AND_SAVE = [
  "osascript", "-e", 'tell application "System Events"', "-e", 'keystroke " "', "-e", 'keystroke "s" using {command down}', "-e", "end tell",
];

/**
 * What a person does, one step at a time. `{app}`, `{project}` and `{fixture}`
 * are filled in. A step whose trigger is null is skipped and reported
 * untested: the Markdown Visual toggle has no shortcut that both apps share,
 * so a scenario file supplies it (docs/ab-benchmark.md). The compile step
 * opens main.tex, then types a space and saves in one script so there is
 * something to rebuild, and ends at the last write of main.pdf rather than the first.
 */
export const DEFAULT_STEPS = [
  { id: "launch", kind: "visual", trigger: ["open", "-n", "{app}"], waitSeconds: 8 },
  { id: "openProject", kind: "visual", trigger: ["open", "-a", "{app}", "{project}"], waitSeconds: 10 },
  { id: "markdownSource", kind: "visual", trigger: ["open", "-a", "{app}", "{project}/large.md"], waitSeconds: 8 },
  { id: "markdownVisual", kind: "visual", trigger: null, waitSeconds: 8 },
  { id: "bigPdf", kind: "visual", trigger: ["open", "-a", "{app}", "{project}/big.pdf"], waitSeconds: 8 },
  {
    id: "compile",
    kind: "file",
    watch: "main.pdf",
    prepare: [{ trigger: ["open", "-a", "{app}", "{project}/main.tex"], waitSeconds: 4 }],
    trigger: EDIT_AND_SAVE,
    waitSeconds: 90,
    quietSeconds: 2,
  },
];

const fill = (words, vars) => words.map((word) => word.replace(/\{(\w+)\}/g, (_, key) => vars[key]));
const run = (words, vars) => {
  const [program, ...programArgs] = fill(words, vars);
  // A failed trigger (a missing Accessibility grant, a refused open) must stop the session, not read as "not measured".
  const result = spawnSync(program, programArgs, { encoding: "utf8" });
  if (result.status !== 0) throw new Error(`${program} exited ${result.status ?? result.signal}: ${(result.stderr ?? "").trim()}`);
};

const userRows = (columns, user) => sh("ps", ["-u", user, "-ww", "-o", columns]);

// What the app runs: pid, a value column and the command line, for appProcesses.
const appRows = (value, user) => userRows(`pid=,ppid=,${value}=,command=`, user);

/** The app's own processes plus the WebKit services launchd runs for them, which `ps` shows only as children of launchd. */
function ownedBy(app, before, user, value) {
  const rows = appRows(value, user);
  const services = new Set();
  for (const line of rows.split("\n")) {
    const match = line.trim().match(/^(\d+)\s+\d+\s+\S+\s+(.*)$/);
    if (!match || before.has(match[1]) || !match[2].startsWith(`${app}/Contents/MacOS/`)) continue;
    const listing = spawnSync("launchctl", ["print", `pid/${match[1]}`], { encoding: "utf8" }).stdout ?? "";
    for (const pid of webkitServicePids(listing)) services.add(pid);
  }
  return appProcesses(rows, before, app, services);
}

// The native app keeps its state under its own identifier, beside the classic one.
const STATE_PREFIXES = (bundleId) => [bundleId, "app.leo1oel.lattice"];

function cleanState(bundleId) {
  const lib = path.join(os.homedir(), "Library");
  const leftovers = [];
  // Through cfprefsd, which caches preferences: deleting only the plist file would let it write the old values back.
  for (const domain of STATE_PREFIXES(bundleId)) spawnSync("defaults", ["delete", domain]);
  for (const sub of ["Application Support", "Caches", "WebKit", "HTTPStorages", "Saved Application State", "Logs", "Preferences"]) {
    const dir = path.join(lib, sub);
    for (const entry of existsSync(dir) ? readdirSync(dir) : []) {
      // Exact names: other builds keep their own folders beside these (such as app.leo1oel.researchwriter.beta).
      const ours = (prefix) => entry === prefix || entry === `${prefix}.plist` || entry === `${prefix}.savedState`;
      if (!STATE_PREFIXES(bundleId).some(ours)) continue;
      rmSync(path.join(dir, entry), { recursive: true, force: true });
      if (existsSync(path.join(dir, entry))) leftovers.push(path.join(dir, entry));
    }
  }
  if (leftovers.length) throw new Error(`state from an earlier session could not be removed, so this run would start warm:\n${leftovers.join("\n")}`);
}

/** From the keystroke to the last write of the file: the build's first write is only the start of TeX's output. */
async function lastWrite(file, before, step) {
  const deadline = Date.now() + step.waitSeconds * 1000;
  while (Date.now() < deadline && statSync(file).mtimeMs === before) await sleep(20);
  if (statSync(file).mtimeMs === before) return null;
  let last = statSync(file).mtimeMs;
  let quietSince = Date.now();
  while (Date.now() < deadline && Date.now() - quietSince < step.quietSeconds * 1000) {
    await sleep(50);
    const now = statSync(file).mtimeMs;
    if (now !== last) { last = now; quietSince = Date.now(); }
  }
  return last;
}

function appInfo(app) {
  return { path: app, version: plistValue(app, "CFBundleShortVersionString"), build: plistValue(app, "CFBundleVersion") };
}

/** Ends the app and what it started, and waits until none of it remains, so the next session's state reset does not race a dying app. */
async function stopApp(app, before, user) {
  const deadline = Date.now() + 30_000;
  for (;;) {
    const left = ownedBy(app, before, user, "rss").processes;
    if (left.length === 0) return;
    for (const process of left) spawnSync("kill", [process.pid]);
    if (Date.now() > deadline) throw new Error(`still running 30 s after the app was stopped: ${left.map((p) => `${p.pid} ${p.command}`).join(", ")}`);
    await sleep(500);
  }
}

async function session(which, app, opts, steps, tag) {
  // One-minute load average before the session's own work: a session that ran beside another build shows here.
  const loadAverageAtStart = Number(os.loadavg()[0].toFixed(2));
  cleanState(opts.bundleId);
  const project = path.join(opts.work, `project-${which}`);
  rmSync(project, { recursive: true, force: true });
  cpSync(opts.fixture, project, { recursive: true });
  if (!opts.noPurge) sh("sudo", ["-n", "purge"]);
  await sleep(3000);
  const stem = path.join(opts.out, "video", `${tag}-${which}`);
  mkdirSync(path.dirname(stem), { recursive: true });
  const [rawFile, logFile] = [`${stem}.gray`, `${stem}.log`];
  const recorder = startRecorder(screenInput(opts.screenDevice), rawFile, logFile, { writeLog: (buffer) => writeFileSync(logFile, buffer) });
  await sleep(1500);
  if (recorder.exitedEarly()) throw new Error(`the screen recorder exited at start; see ${logFile}`);
  // Taken after the recorder starts and before the app launches: what the app runs afterwards is new.
  const before = pidSet(userRows("pid=", opts.labUser));
  const vars = { app, project, fixture: opts.fixture };
  const marks = [];
  const measured = {};
  for (const step of steps) {
    if (!step.trigger) { measured[step.id] = null; continue; }
    for (const prep of step.prepare ?? []) { run(prep.trigger, vars); await sleep(prep.waitSeconds * 1000); }
    const file = step.watch ? path.join(project, step.watch) : null;
    const mtime = file ? statSync(file).mtimeMs : 0;
    const at = Date.now() / 1000;
    run(step.trigger, vars);
    if (file) {
      const last = await lastWrite(file, mtime, step);
      measured[step.id] = last === null ? null : { ms: last - at * 1000 };
    } else {
      marks.push({ id: step.id, at, until: at + step.waitSeconds });
      await sleep(step.waitSeconds * 1000);
    }
  }
  const owned = (value) => ownedBy(app, before, opts.labUser, value);
  const working = owned("rss");
  const workingMemoryMiB = totalRssMb(working.text);
  // Stopped before the idle window so its encoding does not count as the app's CPU.
  await recorder.stop();
  const stoppedAt = Date.now() / 1000;
  const cpuBefore = owned("time").text;
  await sleep(60_000);
  const cpuAfter = owned("time").text;
  const idle = owned("rss");
  const idleMemoryMiB = totalRssMb(idle.text);
  await stopApp(app, before, opts.labUser);
  const { frames, times } = readRecording(rawFile, logFile, { wallClockNow: marks[0]?.at });
  for (const mark of marks) measured[mark.id] = visualEvents(frames, times, mark.at, { until: mark.until, recordedUntil: stoppedAt });
  if (!opts.keepRaw) rmSync(rawFile, { force: true });
  const names = (list) => list.processes.map((p) => ({ name: p.command, rssKB: Number(p.value) }));
  return { which, loadAverageAtStart, measured, workingMemoryMiB, idleMemoryMiB, idleCpuPercent: cpuPercent(cpuBefore, cpuAfter, 60), counted: { working: names(working), idle: names(idle) } };
}

/**
 * Window-list helper: prints the epoch seconds at which the process first has an on-screen window of
 * normal size, or "none" at the deadline. Reading the window list needs no Screen Recording grant.
 */
const WINDOW_HELPER = `
import CoreGraphics
import Foundation
let pid = Int32(CommandLine.arguments[1])!
let deadline = Date().timeIntervalSince1970 + Double(CommandLine.arguments[2])!
while Date().timeIntervalSince1970 < deadline {
  let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]] ?? []
  for w in list where (w["kCGWindowOwnerPID"] as? Int32) == pid && (w["kCGWindowLayer"] as? Int) == 0 {
    let b = w["kCGWindowBounds"] as? [String: Double] ?? [:]
    if (b["Width"] ?? 0) >= 300 && (b["Height"] ?? 0) >= 200 {
      print(Date().timeIntervalSince1970); exit(0)
    }
  }
  usleep(5000)
}
print("none")
`;

/** Without a screen grant or a second account: the time to the first window from the window list, and memory and CPU by process. */
async function lightSession(which, app, opts) {
  const loadAverageAtStart = Number(os.loadavg()[0].toFixed(2));
  const user = os.userInfo().username;
  cleanState(opts.bundleId);
  const project = path.join(opts.work, `project-${which}`);
  rmSync(project, { recursive: true, force: true });
  cpSync(opts.fixture, project, { recursive: true });
  await sleep(3000);
  const before = pidSet(userRows("pid=", user));
  const exe = path.join(app, "Contents/MacOS", plistValue(app, "CFBundleExecutable"));
  // A proxy that refuses connections keeps the updater from reaching its feed; loopback stays direct for the sidecar.
  const blackhole = "http://127.0.0.1:9";
  // What launchd gives an app, plus the proxy: the driver's own environment holds session secrets and a PATH that decides which tools the sidecar finds.
  const env = { HOME: os.homedir(), USER: os.userInfo().username, LOGNAME: os.userInfo().username, TMPDIR: process.env.TMPDIR ?? "/tmp/", SHELL: "/bin/zsh", PATH: "/usr/bin:/bin:/usr/sbin:/sbin", HTTPS_PROXY: blackhole, https_proxy: blackhole, NO_PROXY: "127.0.0.1,localhost", no_proxy: "127.0.0.1,localhost" };
  const at = Date.now() / 1000;
  const child = spawn(exe, [], { env, stdio: "ignore", detached: true, cwd: "/" });
  child.unref();
  const found = spawnSync(opts.windowHelper, [String(child.pid), "20"], { encoding: "utf8" }).stdout.trim();
  const measured = {};
  measured.launch = found === "none" || found === "" ? null : { firstChangeMs: (Number(found) - at) * 1000, settledMs: null };
  if (measured.launch === null) throw new Error(`${which}: no window of the app appeared within 20 s of its launch`);
  // Opening the project and both heavy files gives the working sample something to hold; `open -a` needs no grant.
  for (const target of [project, path.join(project, "large.md"), path.join(project, "big.pdf")]) {
    spawnSync("open", ["-a", app, target]);
    await sleep(4000);
  }
  await sleep(4000);
  const owned = (value) => ownedBy(app, before, user, value);
  const working = owned("rss");
  const workingMemoryMiB = totalRssMb(working.text);
  const cpuBefore = owned("time").text;
  await sleep(60_000);
  const cpuAfter = owned("time").text;
  const idle = owned("rss");
  const idleMemoryMiB = totalRssMb(idle.text);
  await stopApp(app, before, user);
    const names = (list) => list.processes.map((p) => ({ name: p.command, rssKB: Number(p.value) }));
  return { which, loadAverageAtStart, measured, workingMemoryMiB, idleMemoryMiB, idleCpuPercent: cpuPercent(cpuBefore, cpuAfter, 60), counted: { working: names(working), idle: names(idle) } };
}

function fixtureCommand(flags) {
  const dir = flags.dir;
  if (!dir) throw new Error("usage: ab-bench.mjs fixture --dir EMPTY_DIR");
  if (existsSync(dir) && readdirSync(dir).length) throw new Error(`${dir} is not empty`);
  const generated = path.join(outputPaths(REPO_ROOT).tmp, "ab-bench-generated");
  rmSync(generated, { recursive: true, force: true });
  sh("node", [path.join(REPO_ROOT, "scripts/gen-perf-fixture.mjs"), generated], { stdio: "inherit" });
  mkdirSync(dir, { recursive: true });
  cpSync(path.join(REPO_ROOT, "src-tauri/templates/tutorial"), dir, { recursive: true });
  // The app writes the tutorial's neurips.sty from the NeurIPS 2026 template under this name (create_tutorial).
  const style = readFileSync(path.join(REPO_ROOT, "src-tauri/templates/neurips-2026/neurips_2026.sty"), "utf8");
  writeFileSync(path.join(dir, "neurips.sty"), style.replace("\\ProvidesPackage{neurips_2026}", "\\ProvidesPackage{neurips}"));
  cpSync(path.join(generated, "large.md"), path.join(dir, "large.md"));
  cpSync(path.join(generated, "reference.pdf"), path.join(dir, "big.pdf"));
  rmSync(generated, { recursive: true, force: true });
  sh("latexmk", ["-pdf", "-interaction=nonstopmode", "-halt-on-error", "main.tex"], { cwd: dir, stdio: "inherit" });
  console.log(`fixture ready at ${dir}`);
}

function writeResults(opts, samples, complete) {
  const result = {
    generatedBy: "scripts/ab-bench.mjs", when: new Date().toISOString(), complete, macos: sh("sw_vers", ["-productVersion"]).trim(),
    runs: opts.runs, mode: opts.light ? "light" : "full", noPurge: opts.noPurge || opts.light, apps: opts.appInfo, summary: summaryOf(samples), samples,
  };
  writeFileSync(path.join(opts.out, "results.json"), JSON.stringify(result, null, 2));
  return result;
}

async function runCommand(flags) {
  const opts = {
    aApp: flags["a-app"], bApp: flags["b-app"], fixture: flags.fixture, out: flags.out, runs: Number(flags.runs ?? 8),
    labUser: flags["lab-user"] ?? "latticeab", screenDevice: flags["screen-device"] ?? null,
    noPurge: Boolean(flags["no-purge"]), updatesDisabled: Boolean(flags["updates-disabled"]), keepRaw: Boolean(flags["keep-raw"]),
    light: Boolean(flags.light),
  };
  if (opts.light) opts.labUser = os.userInfo().username;
  if (!opts.out || !opts.fixture || !opts.aApp || !opts.bApp) {
    console.error("run needs --a-app, --b-app, --fixture and --out");
    process.exit(2);
  }
  const rounds = schedule(opts.runs);
  preflight(opts);
  opts.appInfo = { A: appInfo(opts.aApp), B: appInfo(opts.bApp) };
  if (!opts.light) opts.screenDevice ??= listScreenDevice();
  // The project copy stays on the internal disk, so open and compile times are not read off an external drive.
  opts.work = mkdtempSync(path.join(os.tmpdir(), "ab-bench-"));
  // Keeps the display awake through the run; it ends with this process.
  spawn("caffeinate", ["-d", "-i", "-w", String(process.pid)], { stdio: "ignore", detached: true }).unref();
  if (opts.light) {
    opts.windowHelper = path.join(opts.work, "window-helper");
    const source = path.join(opts.work, "window-helper.swift");
    writeFileSync(source, WINDOW_HELPER);
    sh("swiftc", ["-O", source, "-o", opts.windowHelper]);
  }
  const steps = opts.light ? [{ id: "launch", light: true }] : flags.scenario ? JSON.parse(readFileSync(flags.scenario, "utf8")) : DEFAULT_STEPS;
  const samples = [];
  for (const { round, warmup, order } of rounds) {
    for (const which of order) {
      const app = which === "A" ? opts.aApp : opts.bApp;
      const sample = opts.light ? await lightSession(which, app, opts) : await session(which, app, opts, steps, `r${round}`);
      console.error(`round ${round}${warmup ? " (warm-up, dropped)" : ""} ${which}: ${JSON.stringify(sample.measured)}`);
      if (warmup) {
        const reading = (value) => (value && typeof value === "object" ? (value.firstChangeMs ?? value.ms ?? null) : value ?? null);
        const dead = steps.filter((step) => (step.trigger || step.light) && reading(sample.measured[step.id]) === null).map((step) => step.id);
        if (dead.length) throw new Error(`warm-up session ${which} measured nothing for ${dead.join(", ")}: check the Accessibility and Screen Recording grants and that the display is awake (full mode)`);
      } else samples.push({ round, ...sample });
      // An app that updated itself mid-run (the feed is cut by a proxy, not by being offline) would leave its later sessions in the wrong median.
      for (const [name, info] of Object.entries(opts.appInfo)) {
        const now = appInfo(info.path);
        if (now.version !== info.version || now.build !== info.build) throw new Error(`app ${name} changed from ${info.version} (${info.build}) to ${now.version} (${now.build}) during the run`);
      }
      // Saved after every session, so a failure later keeps what was measured.
      writeResults(opts, samples, false);
    }
  }
  rmSync(opts.work, { recursive: true, force: true });
  console.log(tableOf(writeResults(opts, samples, true)));
}

/* ----------------------------------------------------------------- report */

const METRICS = [
  ["launch", "Start to first window (ms; cold only after purge)", (s) => s.measured.launch?.firstChangeMs],
  ["launchSettled", "Cold start to settled (ms)", (s) => s.measured.launch?.settledMs],
  ["openProject", "Open project to editor first frame (ms)", (s) => s.measured.openProject?.firstChangeMs],
  ["markdownSource", "Open Markdown, source (ms)", (s) => s.measured.markdownSource?.settledMs],
  ["markdownVisual", "Open Markdown, Visual (ms)", (s) => s.measured.markdownVisual?.settledMs],
  ["bigPdf", "Open large PDF (ms)", (s) => s.measured.bigPdf?.settledMs],
  ["compile", "Compile to PDF (ms)", (s) => s.measured.compile?.ms],
  ["workingMemory", "Memory after the steps, processes the app started (MiB)", (s) => s.workingMemoryMiB],
  ["idleMemory", "Memory after 60 s idle (MiB)", (s) => s.idleMemoryMiB],
  ["idleCpu", "Idle CPU over 60 s (% of one core)", (s) => s.idleCpuPercent],
];

function summaryOf(samples) {
  const summary = {};
  for (const [id, , pick] of METRICS) {
    summary[id] = {};
    for (const which of ["A", "B"]) {
      const values = samples.filter((s) => s.which === which).map(pick).filter((v) => typeof v === "number");
      summary[id][which] = values.length ? summarize(values) : null;
    }
  }
  return summary;
}

const fmt = (s) => (s ? `${s.median.toFixed(s.median < 10 ? 2 : 0)} (${s.min.toFixed(s.min < 10 ? 2 : 0)}–${s.max.toFixed(s.max < 10 ? 2 : 0)}, n=${s.n})` : "not measured");

function tableOf(result, sizes) {
  const partial = result.complete === true ? [] : [`**Partial run**: it stopped after ${result.samples.length} kept sessions; do not quote these numbers.`, ""];
  if (result.mode === "light") partial.push("**Light mode**: launch is timed to the first window from the window list with no purge, so it is a warm-cache launch. Memory and CPU are summed over the app's processes. Cold start to settled, project open, Markdown, PDF and compile times are not yet measured; they need a session with screen recording and keystroke access.", "");
  const label = (which) => (result.apps ? `${result.apps[which].version} (${result.apps[which].build})` : which);
  const rows = [`| Metric | A: ${label("A")} median (range) | B: ${label("B")} median (range) |`, "| --- | --- | --- |"];
  for (const [id, label] of METRICS) rows.push(`| ${label} | ${fmt(result.summary[id].A)} | ${fmt(result.summary[id].B)} |`);
  if (sizes) {
    const [a, b] = sizes;
    rows.push(`| Installed size (MiB on disk) | ${a.installedMiB.toFixed(0)} | ${b.installedMiB.toFixed(0)} |`, `| DMG (MB) | ${a.dmgMB.toFixed(1)} | ${b.dmgMB.toFixed(1)} |`, `| Update archive (MB) | ${a.updateMB.toFixed(1)} | ${b.updateMB.toFixed(1)} |`);
  }
  return [...partial, ...rows].join("\n");
}

// Fails when a metric is measured in one run but not the other, or when nothing was compared at all.
function compareCommand(first, second) {
  const results = [first, second].map((file) => JSON.parse(readFileSync(file, "utf8")));
  const [one, two] = results.map((result) => result.summary);
  let ok = true;
  results.forEach((result, i) => {
    if (result.complete !== true) {
      ok = false;
      console.log(`FAIL ${[first, second][i]} is not a complete run (it stopped after ${result.samples.length} sessions)`);
    }
  });
  let compared = 0;
  for (const [id, label] of METRICS) {
    for (const which of ["A", "B"]) {
      const [x, y] = [one[id]?.[which], two[id]?.[which]];
      if (!x && !y) continue;
      if (!x || !y) {
        ok = false;
        console.log(`FAIL ${label} ${which}: measured in only one of the two runs`);
        continue;
      }
      const agree = repeatsAgree(x.median, y.median);
      ok &&= agree;
      compared += 1;
      console.log(`${agree ? "ok  " : "FAIL"} ${label} ${which}: ${x.median.toFixed(2)} vs ${y.median.toFixed(2)}`);
    }
  }
  if (compared === 0) {
    console.log("FAIL nothing was measured in both runs");
    ok = false;
  }
  process.exit(ok ? 0 : 1);
}

async function main() {
  const { positional, flags } = parseArgs(process.argv.slice(2));
  const [command, ...rest] = positional;
  if (command === "sizes") {
    const dir = flags.dir ?? path.join(outputPaths(REPO_ROOT).tmp, "ab-bench-downloads");
    const sizes = [
      [flags.a ?? "v0.16.19", flags["a-prefix"] ?? "Lattice", flags["a-local"]],
      [flags.b ?? "latest", flags["b-prefix"] ?? "Lattice-native", flags["b-local"]],
    ].map(([tag, prefix, local]) => sizesFor(local ? "local" : resolveTag(tag), dir, prefix, local));
    const out = flags.out ?? path.join(dir, "sizes.json");
    writeFileSync(out, JSON.stringify(sizes, null, 2));
    console.log(JSON.stringify(sizes, null, 2));
  } else if (command === "run") await runCommand(flags);
  else if (command === "fixture") fixtureCommand(flags);
  else if (command === "schedule") console.log(schedule(Number(flags.runs ?? 8)).map((r) => `${r.round}${r.warmup ? " warm-up" : ""}: ${r.order.join(" then ")}`).join("\n"));
  else if (command === "compare") compareCommand(rest[0], rest[1]);
  else if (command === "table") console.log(tableOf(JSON.parse(readFileSync(rest[0], "utf8")), rest[1] && JSON.parse(readFileSync(rest[1], "utf8"))));
  else {
    console.error("usage: ab-bench.mjs sizes|run|schedule|compare|table (see the file header)");
    process.exit(1);
  }
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) await main();
