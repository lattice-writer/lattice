// How ci:local (scripts/ci-local.mjs) shares a Mac through scripts/inapp-lock:
// windowed stages hold the lock, heavy builds wait out a quiet holder.
import { execFileSync, spawnSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { setTimeout as sleep } from "node:timers/promises";
import { INAPP_WAIT_S } from "./ci-local-baseline-stage.mjs";

const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const git = (...args) => execFileSync("git", args, { cwd: repo, encoding: "utf8" }).trim();
// scripts/inapp-lock's file, which INAPP_LOCK_FILE moves for both.
const PERF_LOCK = process.env.INAPP_LOCK_FILE ?? "/tmp/lattice-inapp-test.lock";
/**
 * Runs a windowed stage under the in-app lock. Waiting for the lock to be free
 * was not enough: a hand test took it while an e2e was running and sent its
 * keys into that run's window (LATA-37 into LATA-16's, 2026-11-19).
 */
export function holdingInappLock(stage) {
  const branch = git("rev-parse", "--abbrev-ref", "HEAD");
  // The e2e stages say so, and builds run beside them; the WebKit benchmark
  // measures, so it is quiet and waits for the running builds first.
  const kind = stage.name === "webkit-bench" ? "quiet" : "e2e";
  return {
    ...stage,
    command: path.join(repo, "scripts", "inapp-lock"),
    args: ["--thread", `ci:local ${branch} ${stage.name}`, "--wait", String(INAPP_WAIT_S), "--kind", kind, "--", stage.command, ...(stage.args ?? [])],
    timeout: stage.timeout + INAPP_WAIT_S * 1000,
  };
}

/**
 * Whether the in-app lock's holder (its record, as scripts/inapp-lock writes
 * it) runs a GPUI e2e scenario: it said so (--kind e2e) and is the live
 * process that holds the file. A record with no kind at all comes from a
 * branch's scripts/inapp-lock from before --kind (lattice#1300); it counts as
 * an e2e when its command is gpui/script/e2e, so gates stop waiting behind
 * those branches' e2e runs. Such a run drives only its own windows, so a
 * build beside it costs it some speed and nothing else, and a waiting gate
 * builds meanwhile and queues for the lock only for its e2e. Any other holder
 * (a perf measurement, a hand test, the WebKit benchmark, plain lockf) keeps
 * the machine quiet, and so does a record left by a holder that was killed
 * before it could clear it, or one that cannot be read.
 */
export function holderRunsE2e(record, holders = lockHolders) {
  const e2e = record?.kind === "e2e" || (record?.kind === undefined && /^(\S*\/)?script\/e2e(\s|$)/.test(record?.command ?? ""));
  if (!e2e || !Number.isInteger(record.pid)) return false;
  try {
    process.kill(record.pid, 0);
  } catch (error) {
    if (error.code !== "EPERM") return false;
  }
  return holders().includes(record.pid);
}

function lockHolders() {
  const out = spawnSync("lsof", ["-t", PERF_LOCK], { encoding: "utf8" }).stdout ?? "";
  return out.split(/\s+/).filter(Boolean).map(Number);
}

/**
 * Whether a holder that wants a quiet machine has the lock: lockf takes it
 * for an instant only when it is free. A quiet holder that took it through
 * scripts/inapp-lock also waits for the builds already running
 * (`inapp-lock build`, buildStage) before it starts, so a build let in beside
 * an e2e never overlaps the measurement queued after it.
 */
function perfLockHeld() {
  if (process.platform !== "darwin" || !existsSync(PERF_LOCK)) return false;
  if (spawnSync("/usr/bin/lockf", ["-k", "-t", "0", PERF_LOCK, "true"], { stdio: "ignore" }).status === 0) return false;
  try {
    return !holderRunsE2e(JSON.parse(readFileSync(PERF_LOCK, "utf8")));
  } catch {
    return true;
  }
}

/** A heavy stage run as a build of scripts/inapp-lock, after no quiet holder has the lock. */
export function buildStage(stage) {
  return { ...stage, command: path.join(repo, "scripts", "inapp-lock"), args: ["build", "--", stage.command, ...(stage.args ?? [])], before: waitForPerfLock };
}

async function waitForPerfLock() {
  for (let checks = 0; perfLockHeld(); checks += 1) {
    if (checks % 4 === 0) console.log(`  waiting: a perf measurement or hand test holds ${PERF_LOCK} (${checks / 4} min so far); a GPUI e2e there would not hold this build`);
    await sleep(15_000);
  }
}
