#!/usr/bin/env node
/**
 * `node scripts/peak-usage.mjs [--interval S] [--out FILE] -- <command> [args]`:
 * runs a command and reports the most memory and the most cores it and its
 * descendants used at once, so a task can declare what a build, a test compile
 * or `pnpm ci:local --headless` really takes instead of a guess
 * (docs/agent-validation.md, "What the validation commands cost").
 *
 * Once a second (`--interval`) it reads every process's parent, resident size
 * and CPU share from `ps`, keeps the ones descended from the command, and sums
 * them. Memory is the sum of their resident sizes (shared pages count once per
 * process, so it reads a little high); cores are the sum of `ps`'s %cpu over
 * 100 (macOS and Linux both give a recent-activity share). A process that
 * detaches from the command, such as an sccache server a build started long
 * ago, is not counted. The command's exit status is this script's.
 *
 * The summary goes to stderr as one `peak-usage:` line, and as JSON to `--out`.
 */
import { spawn, spawnSync } from "node:child_process";
import { writeFileSync } from "node:fs";
import { isMain } from "./lib/util.mjs";

/** Parses `ps -A -o pid=,ppid=,rss=,pcpu=` output into rows. */
export function parsePs(text) {
  return text
    .split("\n")
    .map((line) => line.trim().split(/\s+/))
    .filter((cells) => cells.length === 4 && cells.every((cell) => cell !== "" && !Number.isNaN(Number(cell))))
    .map(([pid, ppid, rssKb, cpu]) => ({ pid: Number(pid), ppid: Number(ppid), rssKb: Number(rssKb), cpu: Number(cpu) }));
}

/** The rows that are `root` or descend from it, summed: resident MiB and cores in use. */
export function treeUsage(rows, root) {
  const children = new Map();
  for (const row of rows) children.set(row.ppid, [...(children.get(row.ppid) ?? []), row]);
  const byPid = new Map(rows.map((row) => [row.pid, row]));
  let rssKb = 0;
  let cpu = 0;
  let processes = 0;
  const stack = byPid.has(root) ? [byPid.get(root)] : [];
  while (stack.length) {
    const row = stack.pop();
    rssKb += row.rssKb;
    cpu += row.cpu;
    processes += 1;
    stack.push(...(children.get(row.pid) ?? []));
  }
  return { rssMiB: rssKb / 1024, cores: cpu / 100, processes };
}

/** Folds samples into the peaks and the mean core use over the run. */
export function summarize(samples, seconds) {
  const peakRss = Math.max(0, ...samples.map((sample) => sample.rssMiB));
  const peakCores = Math.max(0, ...samples.map((sample) => sample.cores));
  const meanCores = samples.length ? samples.reduce((sum, sample) => sum + sample.cores, 0) / samples.length : 0;
  return { seconds: Math.round(seconds), samples: samples.length, peakRssMiB: Math.round(peakRss), peakCores: Number(peakCores.toFixed(1)), meanCores: Number(meanCores.toFixed(1)) };
}

function sample(root) {
  const ps = spawnSync("ps", ["-A", "-o", "pid=,ppid=,rss=,pcpu="], { encoding: "utf8", maxBuffer: 16 * 1024 * 1024 });
  return ps.status === 0 ? treeUsage(parsePs(ps.stdout), root) : null;
}

async function main() {
  const argv = process.argv.slice(2);
  const separator = argv.indexOf("--");
  if (separator < 0 || separator === argv.length - 1) {
    console.error("usage: node scripts/peak-usage.mjs [--interval SECONDS] [--out FILE] -- <command> [args]");
    process.exit(2);
  }
  const options = argv.slice(0, separator);
  const flag = (name) => (options.includes(name) ? options[options.indexOf(name) + 1] : undefined);
  const interval = Number(flag("--interval") ?? 1) * 1000;
  const started = Date.now();
  const child = spawn(argv[separator + 1], argv.slice(separator + 2), { stdio: "inherit" });
  const samples = [];
  const timer = setInterval(() => {
    const usage = child.pid && sample(child.pid);
    if (usage) samples.push(usage);
  }, interval);
  const forward = (name) => process.on(name, () => child.kill(name));
  for (const name of ["SIGINT", "SIGTERM", "SIGHUP"]) forward(name);
  const status = await new Promise((resolve) => child.on("close", (code, signal) => resolve(code ?? (signal ? 1 : 0))));
  clearInterval(timer);
  const summary = summarize(samples, (Date.now() - started) / 1000);
  console.error(`peak-usage: peak ${summary.peakRssMiB} MiB resident and ${summary.peakCores} cores (mean ${summary.meanCores}) over ${summary.seconds} s, ${summary.samples} samples`);
  if (flag("--out")) writeFileSync(flag("--out"), `${JSON.stringify({ command: argv.slice(separator + 1), status, ...summary }, null, 2)}\n`);
  process.exit(status);
}

if (isMain(import.meta.url)) await main();
