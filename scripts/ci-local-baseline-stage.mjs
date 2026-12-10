/**
 * The stage that records the merge base's GPUI e2e on this Mac for
 * scripts/ci-local.mjs, split out of it to keep that file readable whole.
 */
import path from "node:path";
import { fileURLToPath } from "node:url";
import { readBaseline } from "./gpui-e2e-light.mjs";
import { CHUNKS, CHUNKS_BUDGET_MS, baselineDir } from "./gpui-main-baseline.mjs";

const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
// How long a windowed stage waits for the in-app lock before it gives up.
export const INAPP_WAIT_S = 3600;
// What gpui-main-baseline.mjs runs its build as under --chunks: a script with
// it builds outside the in-app lock as an `inapp-lock build` (mainBaselineStage).
export const CHUNKED_BUILD = '"build", "--", "node", "scripts/gpui-build.mjs"';

/**
 * Records the merge base's GPUI e2e on this Mac (scripts/gpui-main-baseline.mjs)
 * in a scratch worktree, unless the baseline directory already holds it.
 *
 * With `verdict` (the e2e's saved verdict, LATTICE_E2E_VERDICT_OUT) it is the
 * lazy form that comes after the e2e: it runs only when that e2e failed
 * (`rescues`), records the baseline unless another run has meanwhile, and
 * passes when every new failure also fails there
 * (scripts/gpui-e2e-verdict.mjs --rejudge), which clears the e2e's failure.
 * With `record` false (`--windowed`, which builds nothing) it never records: the
 * eager form is `blocked`, and the lazy form fails when the baseline is missing.
 */
export function mainBaselineStage(mergeBase, verdict = null, record = true) {
  if (!verdict && readBaseline(mergeBase)?.exact) return { name: "gpui-main", skip: `this Mac's main baseline has ${mergeBase.slice(0, 9)}` };
  // One per run: two threads' ci:local on the same Mac shared one path, and
  // the second's `git worktree remove` pulled the tree from under the first's
  // baseline (spawnSync git ENOENT once its e2e had finished).
  const worktree = path.join(baselineDir(), "..", `ci-local-main-${process.pid}`);
  // It takes the in-app lock itself, per chunk of the e2e, so main's gate and
  // build run without it (27-40 min holds when the whole run held it, LATA-104).
  // A merge base whose script still builds bare under --chunks (before this
  // change) runs whole under the lock, so no quiet holder measures beside its build.
  const lock = `"${path.join(repo, "scripts", "inapp-lock")}" --thread "ci:local gpui-main $2" --wait ${INAPP_WAIT_S} --kind e2e --`;
  const recordMain = `git worktree remove --force "$1" 2>/dev/null; git worktree add --detach "$1" "$2" && (cd "$1" && if grep -qF '${CHUNKED_BUILD}' scripts/gpui-main-baseline.mjs; then node scripts/gpui-main-baseline.mjs --sha "$2" --chunks ${CHUNKS}; else ${lock} node scripts/gpui-main-baseline.mjs --sha "$2"; fi); status=$?; git worktree remove --force "$1"`;
  // The script's own bounds (the gate's 45 min, the build's 90, the chunks'
  // budget), so it writes its record and the worktree comes off before this kills it.
  const timeout = (45 + 90 + 5) * 60_000 + CHUNKS_BUDGET_MS;
  // That worktree is a checkout of its own, already in the shared build dir:
  // under this checkout's LATTICE_BUILD_ROOT its gate would write its logs
  // and verdicts over this checkout's (scripts/lib/build-root.mjs).
  const env = { LATTICE_BUILD_ROOT: "" };
  if (!verdict && !record) {
    return { name: "gpui-main", blocked: `${mergeBase.slice(0, 9)} has no main baseline on this Mac, and --windowed builds nothing; run pnpm ci:local, which records it` };
  }
  if (!verdict) {
    return {
      name: "gpui-main",
      why: `the merge base's e2e on this Mac, for the baseline (${mergeBase.slice(0, 9)})`,
      locksItself: true,
      env,
      command: "sh",
      args: ["-c", `${recordMain}; exit $status`, "sh", worktree, mergeBase],
      timeout,
    };
  }
  return {
    name: "gpui-main",
    why: `the e2e failed beyond the older baseline: the merge base's own (${mergeBase.slice(0, 9)}), and those failures judged against it`,
    rescues: "gpui-e2e",
    locksItself: true,
    env,
    command: "sh",
    args: ["-c", `[ -f "$3" ] || { echo "gpui-main: the e2e saved no verdict (it did not finish), so a baseline would not settle it"; exit 1; }; [ -f "$4" ] || { ${record ? `${recordMain}; [ $status = 0 ] || exit $status` : `echo "gpui-main: ${mergeBase.slice(0, 9)} has no main baseline on this Mac, and --windowed builds nothing; run pnpm ci:local, which records it"; exit 1`}; }; exec node scripts/gpui-e2e-verdict.mjs --rejudge "$3" --baseline "$4"`, "sh", worktree, mergeBase, verdict, path.join(baselineDir(), `known-failures@${mergeBase}.json`)],
    timeout,
  };
}

