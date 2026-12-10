// Full mode of scripts/ab-bench.mjs: one session of one app, screen-recorded,
// driven step by step the way a person would, with memory and idle CPU after.
import { execFileSync, spawnSync } from "node:child_process";
import { cpSync, mkdirSync, rmSync, statSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { cleanState, ownedBy, stopApp, userRows } from "./apps.mjs";
import { readRecording, screenInput, startRecorder } from "./recording.mjs";
import { cpuPercent, pidSet, totalRssMb, visualEvents } from "./stats.mjs";

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const sh = (cmd, args, options = {}) => execFileSync(cmd, args, { encoding: "utf8", ...options });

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

export async function session(which, app, opts, steps, tag) {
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
