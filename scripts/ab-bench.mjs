#!/usr/bin/env node
/**
 * Black-box A/B benchmark: Lattice A (the classic v0.16.19 build) against
 * Lattice B (the native Mac build), both driven from outside the way a person
 * would drive them. docs/ab-benchmark.md is the playbook; this header is the
 * command list.
 *
 *   node scripts/ab-bench.mjs sizes   [--a v0.16.19] [--b latest] [--a-prefix Lattice] [--b-prefix Lattice-native] [--dir DIR]
 *   node scripts/ab-bench.mjs run     --a-app PATH --b-app PATH --fixture DIR --out DIR
 *                                     [--runs 7] [--scenario FILE] [--lab-user latticetest]
 *                                     [--screen-device 1] [--no-purge] [--updates-disabled]
 *   node scripts/ab-bench.mjs schedule [--runs 7]
 *   node scripts/ab-bench.mjs compare RESULT_1.json RESULT_2.json   (the 10% repeat check)
 *   node scripts/ab-bench.mjs table   RESULT.json [SIZES.json]      (Markdown table)
 *
 * `sizes` needs only the network and `gh`. `run` launches the two apps, so it
 * refuses to start anywhere but the isolated lab account (see preflight).
 * Both apps carry one bundle identifier, so one copy is renamed (Lattice A.app,
 * Lattice B.app) and only one runs at a time.
 */
import { execFileSync, spawn, spawnSync } from "node:child_process";
import { cpSync, existsSync, mkdirSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { cpuPercent, repeatsAgree, schedule, summarize, totalRssMb, visualEvents } from "./ab-bench/stats.mjs";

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
function sizesFor(tag, dir, prefix) {
  const target = path.join(dir, tag, prefix);
  mkdirSync(target, { recursive: true });
  const have = (suffix) => readdirSync(target).find((name) => name.startsWith(`${prefix}_`) && name.endsWith(suffix));
  if (!have("_aarch64.dmg") || !have("_aarch64.app.tar.gz")) {
    const args = ["release", "download", tag, "-R", REPO, "--dir", target, "--clobber", "-p", `${prefix}_*_aarch64.dmg`, "-p", `${prefix}_*_aarch64.app.tar.gz`];
    sh("gh", args, { stdio: "inherit" });
  }
  const dmg = path.join(target, have("_aarch64.dmg"));
  const archive = path.join(target, have("_aarch64.app.tar.gz"));
  const unpacked = path.join(target, "unpacked");
  rmSync(unpacked, { recursive: true, force: true });
  mkdirSync(unpacked);
  sh("tar", ["-xzf", archive, "-C", unpacked]);
  const app = readdirSync(unpacked).find((name) => name.endsWith(".app"));
  return {
    tag,
    prefix,
    version: sh("/usr/libexec/PlistBuddy", ["-c", "Print :CFBundleShortVersionString", path.join(unpacked, app, "Contents/Info.plist")]).trim(),
    installedMiB: folderBytes(path.join(unpacked, app)) / 1048576, // the unit of the 343 and 510 MB figures
    dmgMB: statSync(dmg).size / 1e6,
    updateMB: statSync(archive).size / 1e6,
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
  if (user !== opts.labUser) problems.push(`must run as the isolated account "${opts.labUser}", not "${user}": it launches and resets the real app's data`);
  for (const [name, app] of [["A", opts.aApp], ["B", opts.bApp]]) {
    if (!app || !existsSync(path.join(app, "Contents/Info.plist"))) problems.push(`app ${name} is not an .app bundle: ${app}`);
  }
  if (problems.length === 0) {
    const [idA, idB] = [plistValue(opts.aApp, "CFBundleIdentifier"), plistValue(opts.bApp, "CFBundleIdentifier")];
    if (idA !== idB) problems.push(`bundle identifiers differ (${idA} vs ${idB}); the A/B contract is one identifier`);
    opts.bundleId = idA;
  }
  if (!/AC Power/.test(sh("pmset", ["-g", "batt"]))) problems.push("not on AC power");
  if (!opts.updatesDisabled) {
    const online = spawnSync("/usr/bin/nc", ["-z", "-G", "3", "github.com", "443"]).status === 0;
    if (online) problems.push("network is up and --updates-disabled was not given: 0.16.19 would update itself to the native build");
  }
  if (!opts.noPurge && spawnSync("sudo", ["-n", "purge"]).status !== 0) problems.push("sudo -n purge fails; cold starts need it (or pass --no-purge and say so in the results)");
  if (spawnSync("ffmpeg", ["-version"]).status !== 0) problems.push("ffmpeg not found");
  for (const file of ["main.pdf", "main.tex", "large.md", "big.pdf"]) {
    if (!existsSync(path.join(opts.fixture, file))) problems.push(`fixture lacks ${file} (see docs/ab-benchmark.md)`);
  }
  const running = sh("ps", ["-axo", "comm="]);
  for (const app of [opts.aApp, opts.bApp]) if (app && running.includes(`${app}/Contents/MacOS`)) problems.push(`${app} is already running`);
  if (problems.length) {
    console.error(`refusing to run:\n- ${problems.join("\n- ")}`);
    process.exit(2);
  }
}

/* ---------------------------------------------------------------- driving */

const KEYSTROKE = (key, modifiers) => ["osascript", "-e", `tell application "System Events" to keystroke "${key}" using {${modifiers}}`];

/**
 * What a person does, one step at a time. `{app}`, `{project}` and `{fixture}`
 * are filled in. A step whose trigger is null is skipped and reported
 * untested: the Markdown Visual toggle has no shortcut that both apps share,
 * so a scenario file supplies it (docs/ab-benchmark.md).
 */
export const DEFAULT_STEPS = [
  { id: "launch", kind: "visual", trigger: ["open", "-n", "{app}"], waitSeconds: 8 },
  { id: "openProject", kind: "visual", trigger: ["open", "-a", "{app}", "{project}"], waitSeconds: 10 },
  { id: "markdownSource", kind: "visual", trigger: ["open", "-a", "{app}", "{project}/large.md"], waitSeconds: 8 },
  { id: "markdownVisual", kind: "visual", trigger: null, waitSeconds: 8 },
  { id: "bigPdf", kind: "visual", trigger: ["open", "-a", "{app}", "{project}/big.pdf"], waitSeconds: 8 },
  { id: "compile", kind: "file", watch: "main.pdf", trigger: KEYSTROKE("s", "command down"), waitSeconds: 60 },
];

const fill = (words, vars) => words.map((word) => word.replace(/\{(\w+)\}/g, (_, key) => vars[key]));

function startRecorder(file, device) {
  const args = ["-y", "-f", "avfoundation", "-framerate", "60", "-capture_cursor", "0", "-use_wallclock_as_timestamps", "1", "-i", `${device}:none`,
    "-vf", "scale=320:200,format=gray", "-c:v", "ffv1", "-vsync", "passthrough", file];
  const child = spawn("ffmpeg", args, { stdio: ["pipe", "ignore", "ignore"] });
  return { stop: () => new Promise((resolve) => { child.on("close", resolve); child.stdin.write("q"); }) };
}

export function readRecording(file) {
  const frames = [];
  const raw = spawnSync("ffmpeg", ["-v", "error", "-i", file, "-f", "rawvideo", "-pix_fmt", "gray", "-"], { maxBuffer: 1 << 30 }).stdout;
  const size = 320 * 200;
  for (let at = 0; at + size <= raw.length; at += size) frames.push(new Uint8Array(raw.subarray(at, at + size)));
  const probe = JSON.parse(sh("ffprobe", ["-v", "error", "-select_streams", "v", "-show_entries", "frame=pts_time", "-of", "json", file]));
  const times = probe.frames.map((frame) => Number(frame.pts_time));
  return { frames, times };
}

const userRows = (columns, user) => sh("ps", ["-u", user, "-o", columns]);

function cleanState(bundleId) {
  const lib = path.join(os.homedir(), "Library");
  for (const sub of ["Application Support", "Caches", "WebKit", "HTTPStorages", "Saved Application State", "Logs"]) {
    for (const entry of existsSync(path.join(lib, sub)) ? readdirSync(path.join(lib, sub)) : []) {
      if (entry.startsWith(bundleId)) rmSync(path.join(lib, sub, entry), { recursive: true, force: true });
    }
  }
  rmSync(path.join(lib, "Preferences", `${bundleId}.plist`), { force: true });
  spawnSync("killall", ["cfprefsd"]);
}

async function session(which, app, opts, steps, out, tag) {
  cleanState(opts.bundleId);
  const project = path.join(opts.work, `project-${which}`);
  rmSync(project, { recursive: true, force: true });
  cpSync(opts.fixture, project, { recursive: true });
  if (!opts.noPurge) sh("sudo", ["-n", "purge"]);
  await sleep(3000);
  const video = path.join(out, "video", `${tag}-${which}.mkv`);
  mkdirSync(path.dirname(video), { recursive: true });
  const recorder = startRecorder(video, opts.screenDevice);
  await sleep(1500);
  const marks = [];
  const vars = { app, project, fixture: opts.fixture };
  const measured = {};
  for (const step of steps) {
    if (!step.trigger) { measured[step.id] = null; continue; }
    const pdf = step.watch ? path.join(project, step.watch) : null;
    const before = pdf ? statSync(pdf).mtimeMs : 0;
    const at = Date.now() / 1000;
    const [program, ...programArgs] = fill(step.trigger, vars);
    spawnSync(program, programArgs);
    if (pdf) {
      const deadline = Date.now() + step.waitSeconds * 1000;
      while (Date.now() < deadline && statSync(pdf).mtimeMs === before) await sleep(20);
      measured[step.id] = statSync(pdf).mtimeMs === before ? null : { ms: statSync(pdf).mtimeMs - at * 1000 };
    } else {
      marks.push({ id: step.id, at });
      await sleep(step.waitSeconds * 1000);
    }
  }
  const idle = userRows("pid=,rss=", opts.labUser);
  const cpuBefore = userRows("pid=,time=", opts.labUser);
  await sleep(60_000);
  const cpuAfter = userRows("pid=,time=", opts.labUser);
  const working = totalRssMb(idle);
  await recorder.stop();
  for (const name of readdirSync(os.tmpdir()).filter((n) => n.startsWith("ab-bench-"))) rmSync(path.join(os.tmpdir(), name), { recursive: true, force: true });
  spawnSync("pkill", ["-u", opts.labUser, "-f", `${app}/Contents`]);
  const { frames, times } = readRecording(video);
  for (const mark of marks) measured[mark.id] = visualEvents(frames, times, mark.at);
  return { which, measured, memoryMB: working, idleCpuPercent: cpuPercent(cpuBefore, cpuAfter, 60) };
}

async function runCommand(flags) {
  const opts = {
    aApp: flags["a-app"], bApp: flags["b-app"], fixture: flags.fixture, out: flags.out, runs: Number(flags.runs ?? 7),
    labUser: flags["lab-user"] ?? "latticetest", screenDevice: flags["screen-device"] ?? "1",
    noPurge: Boolean(flags["no-purge"]), updatesDisabled: Boolean(flags["updates-disabled"]),
  };
  const rounds = schedule(opts.runs);
  preflight(opts);
  opts.work = path.join(opts.out, "work");
  mkdirSync(opts.work, { recursive: true });
  const steps = flags.scenario ? JSON.parse(readFileSync(flags.scenario, "utf8")) : DEFAULT_STEPS;
  const samples = [];
  for (const { round, warmup, order } of rounds) {
    for (const which of order) {
      const sample = await session(which, which === "A" ? opts.aApp : opts.bApp, opts, steps, opts.out, `r${round}`);
      console.error(`round ${round}${warmup ? " (warm-up, dropped)" : ""} ${which}: ${JSON.stringify(sample.measured)}`);
      if (!warmup) samples.push({ round, ...sample });
    }
  }
  const result = { generatedBy: "scripts/ab-bench.mjs", when: new Date().toISOString(), macos: sh("sw_vers", ["-productVersion"]).trim(), runs: opts.runs, noPurge: opts.noPurge, summary: summaryOf(samples), samples };
  writeFileSync(path.join(opts.out, "results.json"), JSON.stringify(result, null, 2));
  console.log(tableOf(result));
}

/* ----------------------------------------------------------------- report */

const METRICS = [
  ["launch", "Cold start to first window (ms)", (s) => s.measured.launch?.firstChangeMs],
  ["launchSettled", "Cold start to settled (ms)", (s) => s.measured.launch?.settledMs],
  ["openProject", "Open project to editor first frame (ms)", (s) => s.measured.openProject?.firstChangeMs],
  ["markdownSource", "Open Markdown, source (ms)", (s) => s.measured.markdownSource?.settledMs],
  ["markdownVisual", "Open Markdown, Visual (ms)", (s) => s.measured.markdownVisual?.settledMs],
  ["bigPdf", "Open large PDF (ms)", (s) => s.measured.bigPdf?.settledMs],
  ["compile", "Compile to PDF (ms)", (s) => s.measured.compile?.ms],
  ["memory", "Memory, all of the user's processes (MB)", (s) => s.memoryMB],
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
  const rows = ["| Metric | A: v0.16.19 median (range) | B: native median (range) |", "| --- | --- | --- |"];
  for (const [id, label] of METRICS) rows.push(`| ${label} | ${fmt(result.summary[id].A)} | ${fmt(result.summary[id].B)} |`);
  if (sizes) {
    const [a, b] = sizes;
    rows.push(`| Installed size (MiB on disk) | ${a.installedMiB.toFixed(0)} | ${b.installedMiB.toFixed(0)} |`, `| DMG (MB) | ${a.dmgMB.toFixed(1)} | ${b.dmgMB.toFixed(1)} |`, `| Update archive (MB) | ${a.updateMB.toFixed(1)} | ${b.updateMB.toFixed(1)} |`);
  }
  return rows.join("\n");
}

function compareCommand(first, second) {
  const [one, two] = [first, second].map((file) => JSON.parse(readFileSync(file, "utf8")).summary);
  let ok = true;
  for (const [id, label] of METRICS) {
    for (const which of ["A", "B"]) {
      if (!one[id][which] || !two[id][which]) continue;
      const agree = repeatsAgree(one[id][which].median, two[id][which].median);
      ok &&= agree;
      console.log(`${agree ? "ok  " : "FAIL"} ${label} ${which}: ${one[id][which].median.toFixed(2)} vs ${two[id][which].median.toFixed(2)}`);
    }
  }
  process.exit(ok ? 0 : 1);
}

async function main() {
  const { positional, flags } = parseArgs(process.argv.slice(2));
  const [command, ...rest] = positional;
  if (command === "sizes") {
    const dir = flags.dir ?? "/Volumes/LatticeBuild/ab-bench/downloads";
    const sizes = [
      [flags.a ?? "v0.16.19", flags["a-prefix"] ?? "Lattice"],
      [flags.b ?? "latest", flags["b-prefix"] ?? "Lattice-native"],
    ].map(([tag, prefix]) => sizesFor(resolveTag(tag), dir, prefix));
    const out = flags.out ?? path.join(dir, "sizes.json");
    writeFileSync(out, JSON.stringify(sizes, null, 2));
    console.log(JSON.stringify(sizes, null, 2));
  } else if (command === "run") await runCommand(flags);
  else if (command === "schedule") console.log(schedule(Number(flags.runs ?? 7)).map((r) => `${r.round}${r.warmup ? " warm-up" : ""}: ${r.order.join(" then ")}`).join("\n"));
  else if (command === "compare") compareCommand(rest[0], rest[1]);
  else if (command === "table") console.log(tableOf(JSON.parse(readFileSync(rest[0], "utf8")), rest[1] && JSON.parse(readFileSync(rest[1], "utf8"))));
  else {
    console.error("usage: ab-bench.mjs sizes|run|schedule|compare|table (see the file header)");
    process.exit(1);
  }
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) await main();
