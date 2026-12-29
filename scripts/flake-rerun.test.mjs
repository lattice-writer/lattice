// @vitest-environment node
import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { parse } from "yaml";

const { jobs } = parse(readFileSync(new URL("../.github/workflows/flake-rerun.yml", import.meta.url), "utf8"));

// A job's `if` as GitHub would read it for one completed run. These conditions
// use only `==`, `!=` and `&&` over strings and numbers, which JavaScript
// evaluates alike; a GitHub function such as `contains()` would throw here.
const conditions = Object.entries(jobs).map(([name, job]) =>
  [name, new Function("github", `return ${job.if}`)]);
const jobsFor = (run) => conditions
  .filter(([, holds]) => holds({ event: { workflow_run: run } }))
  .map(([name]) => name);

const BOT = "github-actions[bot]";
const run = (conclusion, attempt, login, event = "push", branch = "main") =>
  ({ conclusion, run_attempt: attempt, triggering_actor: { login }, event, head_branch: branch });

// Intent (the user's ask): one automatic re-run, no runner held while it runs,
// and the re-run's own completion records the pass or reports the failure once,
// apart from a person's re-run, never taking a cancellation for a pass.
describe("flake-rerun.yml", () => {
  it("picks the right job for every completion, up to a third attempt", () => {
    // Every conclusion GitHub gives a run.
    const conclusions = ["success", "failure", "cancelled", "timed_out", "skipped", "neutral", "action_required", "stale", "startup_failure"];
    for (const conclusion of conclusions) {
      for (const event of ["push", "pull_request", "workflow_dispatch", "schedule"]) {
        for (const branch of ["main", "fix/reopen"]) {
          for (const attempt of [1, 2, 3]) {
            for (const login of [BOT, "a-person"]) {
              const onMain = event === "push" && branch === "main";
              let expected = [];
              if (conclusion === "success") expected = attempt > 1 ? ["record"] : [];
              else if (onMain && attempt === 1 && conclusion === "failure") expected = ["rerun"];
              else if (onMain && attempt === 2 && login === BOT) expected = ["verdict"];
              const completion = run(conclusion, attempt, login, event, branch);
              expect(jobsFor(completion), JSON.stringify(completion)).toEqual(expected);
            }
          }
        }
      }
    }
  });
});
