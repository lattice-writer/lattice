import { readFileSync } from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";
import { parse } from "yaml";
import { runWorkflow, type Value, type Workflow } from "./lib/workflow-conditions";

// The Intel Mac build may only ever add to a release the Apple silicon
// workflow already published (docs/release-process.md, "macos-intel.yml").
const repo = path.resolve(__dirname, "..");
const read = (file: string) => readFileSync(path.join(repo, file), "utf8");
const intel = parse(read(".github/workflows/macos-intel.yml")) as Workflow & {
  jobs: Record<string, { "runs-on"?: string; outputs?: Record<string, string> }>;
};
const release = parse(read(".github/workflows/release.yml")) as Workflow;

const runFor = (github: Record<string, Value>) => runWorkflow(intel, github, {});

const releaseRun = (workflowRun: Record<string, Value>) => ({
  event_name: "workflow_run",
  event: { workflow_run: { name: release.name, event: "push", head_branch: "v0.30.0", conclusion: "success", ...workflowRun } },
});

describe("the macOS Intel workflow", () => {
  it("starts from the Release workflow's runs, which does not wait on or call it", () => {
    expect(intel.on.workflow_run).toEqual({ workflows: [release.name], types: ["completed"] });
    expect(Object.keys(release.on)).not.toContain("workflow_run");
    expect(Object.keys(release.on)).not.toContain("workflow_call");
  });

  it("ships only the native app: no classic build, tauri-action or Tauri smoke", () => {
    expect(Object.keys(intel.jobs).sort()).toEqual(["attach", "native", "native-smoke"]);
    const actions = Object.values(intel.jobs).flatMap((job) => job.steps ?? []).map((step) => step.uses ?? "");
    expect(actions.filter((uses) => uses.startsWith("tauri-apps/tauri-action"))).toEqual([]);
    expect(intel.jobs["native-smoke"]["runs-on"]).toMatch(/intel/);
  });

  it("builds, smokes and attaches for a published tag release", () => {
    expect(runFor(releaseRun({})).jobs).toEqual(["native", "native-smoke", "attach"]);
  });

  it.each([
    ["a failed Release run", releaseRun({ conclusion: "failure" })],
    ["a cancelled Release run", releaseRun({ conclusion: "cancelled" })],
  ])("does nothing after %s, which published nothing", (_, github) => {
    expect(runFor(github).jobs).toEqual([]);
  });

  it.each([
    ["a pull request", { event_name: "pull_request" }],
    ["a run by hand", { event_name: "workflow_dispatch" }],
    ["a Release run that no tag push started", releaseRun({ event: "workflow_dispatch", head_branch: "main" })],
  ])("checks %s and publishes nothing", (_, github) => {
    const run = runFor(github);
    expect(run.jobs).not.toContain("attach");
    expect(run.jobs).toContain("native-smoke");
  });

  it("gives only attach, which every check gates, the right to write", () => {
    expect(intel.permissions).toEqual({ contents: "read" });
    const writers = Object.entries(intel.jobs).filter(([, job]) => job.permissions?.contents === "write").map(([name]) => name);
    expect(writers).toEqual(["attach"]);
    expect(intel.jobs.attach.needs).toEqual(["native", "native-smoke"]);
  });
});

// A release's Intel run whose first attempt fails is re-run once, including
// one GitHub failed without creating native-smoke and attach (v0.16.4).
describe("the macOS Intel retry workflow", () => {
  const retry = parse(read(".github/workflows/macos-intel-retry.yml")) as Workflow;
  const intelRun = (workflowRun: Record<string, Value>) => ({
    event_name: "workflow_run",
    event: { workflow_run: { name: intel.name, event: "workflow_run", conclusion: "failure", run_attempt: 1, ...workflowRun } },
  });

  it("follows the macOS Intel workflow and may re-run it, nothing more", () => {
    expect(retry.on.workflow_run).toEqual({ workflows: [intel.name], types: ["completed"] });
    expect(retry.permissions).toEqual({ actions: "write" });
  });

  it("re-runs a release's failed first attempt", () => {
    expect(runWorkflow(retry, intelRun({}), {}).jobs).toEqual(["rerun"]);
  });

  it.each([
    ["a passing attempt", { conclusion: "success" }],
    ["the skipped run after a failed Release", { conclusion: "skipped" }],
    ["a second attempt, whose failure is real", { run_attempt: 2 }],
    ["a pull request's run", { event: "pull_request" }],
    ["a run by hand", { event: "workflow_dispatch" }],
  ])("leaves %s alone", (_, workflowRun) => {
    expect(runWorkflow(retry, intelRun(workflowRun), {}).jobs).toEqual([]);
  });
});
