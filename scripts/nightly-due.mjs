#!/usr/bin/env node
/**
 * `node scripts/nightly-due.mjs`: the nightly's due gate
 * (.github/workflows/nightly-e2e.yml, docs/agent-validation.md). A night is
 * proven by a run of this workflow whose e2e job ran to success, and no later
 * run of it starts another full e2e. A night that stays red gets at most
 * MAX_PASSES passes that ran to the end: what merges after the last one
 * starts waits for the next night. A run that skipped its e2e, was cancelled
 * or stopped part way is not a pass, so the night's later crons and
 * dispatches retry it.
 *
 * A run by hand goes through the same gate, so it skips a finished night
 * too; its `force` input runs it anyway. Any failure of the API below
 * runs the night: a duplicate night costs Mac time, a lost one a day.
 *
 * Writes `run` and `why` to $GITHUB_OUTPUT; the decision, with the night's
 * runs and what each e2e did, to $GITHUB_STEP_SUMMARY; and an annotation
 * on a skipped run saying the night already has a green e2e, so its green
 * tick cannot stand for a scenario it did not run. `--dry-run` prints the decision instead, for a hand
 * check against the real runs.
 */
import { execFileSync } from "node:child_process";
import { appendFileSync } from "node:fs";
import { isMain } from "./lib/util.mjs";

// The UTC hour the night begins: the 18:37 primary and the 19:47 and 21:17
// backups all fall in the night that starts at 18:00, whatever hour GitHub
// starts them (it delays scheduled runs by hours), and a run by hand does too.
export const NIGHT_START_HOUR = 18;
export const MAX_PASSES = 2;
// The workflow step that succeeds only after a pass ran to the end. A failed
// e2e job alone cannot tell a red pass from a run that stopped part way.
export const PASS_STEP = "The pass ran to the end";
const DAY_MS = 86_400_000;
const WORKFLOW = "nightly-e2e.yml";

/** When the night that `now` falls in began: 18:00 UTC today, or yesterday's when `now` is before it. */
export function nightStart(now) {
  const start = Date.UTC(now.getUTCFullYear(), now.getUTCMonth(), now.getUTCDate(), NIGHT_START_HOUR);
  return start > now.getTime() ? start - DAY_MS : start;
}

/**
 * The e2e job of a run's job list when it ran to success, and null when it
 * did not: a skipped job (the gate said no), a cancelled one (the run was
 * cancelled before or during it) and a failed one all prove nothing.
 */
export function greenE2e(jobs) {
  return (jobs ?? []).find((job) => job.name.startsWith("e2e") && job.conclusion === "success") ?? null;
}

/** Whether a run's e2e job ran a whole pass, green or red. */
export function completedPass(jobs) {
  return (jobs ?? []).some((job) => job.name.startsWith("e2e") && (job.steps ?? []).some((step) => step.name === PASS_STEP && step.conclusion === "success"));
}

/** What one run of the night did with its e2e, for the step summary. */
function attempt(run, jobs) {
  const e2e = (jobs ?? []).find((job) => job.name.startsWith("e2e")) ?? null;
  return { id: run.id, event: run.event, sha: (run.head_sha ?? "").slice(0, 9), e2e: e2e?.conclusion ?? e2e?.status ?? "none" };
}

/**
 * What this run should do: `{ run, why, attempts }`. `runs` are the
 * workflow's runs as the API lists them (newest first), `jobsOf` gives one
 * run's jobs, and `attempts` is what each run of the night did with its e2e.
 */
export async function decide({ self, runs, jobsOf, now, force = false }) {
  if (force) return { run: true, why: "forced by hand", attempts: [] };
  const since = nightStart(now);
  const attempts = [];
  let passes = 0;
  for (const run of runs ?? []) {
    if (run.id === self || Date.parse(run.created_at) < since) continue;
    const jobs = await jobsOf(run.id);
    attempts.push(attempt(run, jobs));
    const green = greenE2e(jobs);
    if (green) {
      return { run: false, why: `the night already has a green e2e (run ${run.id}${run.head_sha ? ` at ${run.head_sha.slice(0, 9)}` : ""})`, attempts };
    }
    if (completedPass(jobs)) passes += 1;
    if (passes === MAX_PASSES) {
      return { run: false, why: `the night already ran ${MAX_PASSES} full passes, neither green; later merges wait for the next night`, attempts };
    }
  }
  const night = new Date(since).toISOString().slice(0, 16).replace("T", " ");
  const tried = attempts.length ? ` in its ${attempts.length} run${attempts.length === 1 ? "" : "s"}` : "";
  return { run: true, why: `no green e2e since ${night} UTC${tried}`, attempts };
}

const oneLine = (text) => String(text).replace(/\s+/g, " ").trim();

/** The step summary: what the gate decided, and what each run of the night did with its e2e. */
export function summary({ run, why, attempts }, now) {
  const night = new Date(nightStart(now)).toISOString().slice(0, 16).replace("T", " ");
  const verdict = run ? `running — ${why}` : `skipped — ${why}`;
  return [
    `### Nightly e2e: ${verdict}`,
    "",
    `The night began at ${night} UTC. It ends at one green e2e, or after ${MAX_PASSES} passes that ran to the end; a run that skipped its e2e, was cancelled or stopped part way is not a pass.`,
    "",
    ...(attempts.length ? ["| run | event | commit | e2e |", "| --- | --- | --- | --- |", ...attempts.map((a) => `| ${a.id} | ${a.event} | ${a.sha} | ${a.e2e} |`), ""] : []),
    ...(run ? [] : ["The e2e job of this run is skipped, so a green tick on this run does not mean the scenario ran tonight."]),
    "",
  ].join("\n");
}

async function main() {
  const dryRun = process.argv.includes("--dry-run");
  const repo = process.env.GITHUB_REPOSITORY;
  const self = Number(process.env.GITHUB_RUN_ID ?? 0);
  const force = process.env.FORCE === "true";
  const now = new Date();
  const api = (route) => JSON.parse(execFileSync("gh", ["api", route], { encoding: "utf8" }));
  let decision;
  try {
    const runs = api(`repos/${repo}/actions/workflows/${WORKFLOW}/runs?per_page=50`).workflow_runs;
    const jobsOf = async (id) => api(`repos/${repo}/actions/runs/${id}/jobs?per_page=100`).jobs;
    decision = await decide({ self, runs, jobsOf, now, force });
  } catch (error) {
    decision = { run: true, why: `could not read the night's runs, so it runs (${oneLine(error.message)})`, attempts: [] };
  }
  if (dryRun) {
    console.log(JSON.stringify(decision, null, 2));
    return;
  }
  if (!process.env.GITHUB_OUTPUT) throw new Error("run this under the workflow, or pass --dry-run");
  appendFileSync(process.env.GITHUB_OUTPUT, `run=${decision.run}\nwhy=${oneLine(decision.why)}\n`);
  if (process.env.GITHUB_STEP_SUMMARY) appendFileSync(process.env.GITHUB_STEP_SUMMARY, summary(decision, now));
  // An annotation, so the run's own page says a skipped run's green tick is
  // not a scenario that ran.
  console.log(`::${decision.run ? "notice" : "warning"} title=Nightly e2e ${decision.run ? "runs" : "skipped"}::${oneLine(decision.why)}`);
  console.log(`nightly-due: ${decision.run ? "run" : "skip"} — ${decision.why}`);
}

if (isMain(import.meta.url)) {
  main().catch((error) => {
    // A gate that cannot decide runs the night, as a failed read of the runs does.
    console.error(`nightly-due: ${error.message}; running`);
    if (process.env.GITHUB_OUTPUT) appendFileSync(process.env.GITHUB_OUTPUT, `run=true\nwhy=${oneLine(`the gate failed, so it runs (${error.message})`)}\n`);
    else process.exit(1);
  });
}
