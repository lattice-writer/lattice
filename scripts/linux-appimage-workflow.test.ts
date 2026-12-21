import { readFileSync } from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";
import { parse } from "yaml";
import { runWorkflow, type Value, type Workflow } from "./lib/workflow-conditions";

// The Linux AppImage may only ever add to a release the Mac workflow already
// published (docs/release-process.md, "linux-appimage.yml"). It builds beside
// the Mac release from the tag push and its attach job waits for the publish.
const repo = path.resolve(__dirname, "..");
const read = (file: string) => readFileSync(path.join(repo, file), "utf8");
const linux = parse(read(".github/workflows/linux-appimage.yml")) as Workflow;
const release = parse(read(".github/workflows/release.yml")) as Workflow;

const SECRETS = { LATTICE_FIRECRAWL_KEY: "firecrawl-secret", LATTICE_FONTS_DEPLOY_KEY: "fonts-secret" };

const runFor = (github: Record<string, Value>) => runWorkflow(linux, github, SECRETS);

/** The `github` context of a version tag push, with `extra` changed. */
const tagPush = (extra: Record<string, Value> = {}) => ({ event_name: "push", ref_name: "v0.15.8", ...extra });

/** The Tauri CLI's arguments in a `pnpm tauri build` step, read as the shell would split them. */
function tauriBuildArguments(run: string) {
  const words = [...run.matchAll(/'([^']*)'|"((?:[^"\\]|\\.)*)"|(\S+)/g)].map((match) => match[1] ?? match[2] ?? match[3]);
  expect(words.slice(0, 3)).toEqual(["pnpm", "tauri", "build"]);
  return words.slice(3);
}

describe("the Linux AppImage workflow", () => {
  // GitHub rejects a workflow whose step has an empty `with:` and runs it as a
  // zero-job failure on every push (run 50797095521 on main).
  it("has no step with an empty with: block, which GitHub refuses to load", () => {
    const empty = Object.entries(linux.jobs ?? {}).flatMap(([job, body]) =>
      ((body as { steps?: { with?: unknown }[] }).steps ?? []).flatMap((step, index) =>
        "with" in step && (step.with === null || Object.keys((step.with as object) ?? {}).length === 0) ? [`${job}[${index}]`] : [],
      ),
    );
    expect(empty).toEqual([]);
  });

  it("starts on the same version tag push as the Release workflow, which does not wait on or call it", () => {
    expect(linux.on.push).toEqual({ tags: ["v*"] });
    expect(release.on.push).toEqual({ tags: ["v*"] });
    expect(linux.on.workflow_run).toBeUndefined();
    expect(Object.keys(release.on)).not.toContain("workflow_run");
    expect(Object.keys(release.on)).not.toContain("workflow_call");
    expect(Object.values(release.jobs).filter((job) => "uses" in job && String(job.uses).includes("linux-appimage"))).toEqual([]);
  });

  it("builds, checks and attaches, with the release's secrets, for a tag push", () => {
    const run = runFor(tagPush());
    expect(run.jobs).toEqual(["build", "smoke", "e2e", "attach"]);
    expect(run.step("build", "Fetch the licensed interface fonts").runs).toBe(true);
    expect(run.step("build", "Build the AppImage").env).toMatchObject({
      LATTICE_FIRECRAWL_KEY: SECRETS.LATTICE_FIRECRAWL_KEY,
    });
  });

  it("makes attach wait for the release to be published before it downloads or uploads anything", () => {
    const steps = linux.jobs.attach.steps ?? [];
    const wait = steps.findIndex((step) => step.run?.includes("wait-for-release.sh"));
    expect(wait).toBeGreaterThan(-1);
    expect(wait).toBeLessThan(steps.findIndex((step) => step.uses?.startsWith("actions/download-artifact")));
  });

  it.each([
    ["a pull request", { event_name: "pull_request" }],
    ["a run by hand", { event_name: "workflow_dispatch" }],
  ])("checks %s without its secrets, and publishes nothing", (_, github) => {
    const run = runFor(github);
    expect(run.jobs).not.toContain("attach");
    expect(run.step("build", "Fetch the licensed interface fonts").runs).toBe(false);
    expect(run.step("build", "Build the AppImage").env).toMatchObject({ LATTICE_FIRECRAWL_KEY: "" });
  });

  it("takes libwayland-client out of the AppImage it builds, before checking or uploading it", () => {
    const name = "Take libwayland-client out of the AppImage";
    expect(runFor(tagPush()).step("build", name).runs).toBe(true);
    expect(runFor({ event_name: "pull_request" }).step("build", name).runs).toBe(true);
    const steps = linux.jobs.build.steps ?? [];
    const at = (matches: (step: (typeof steps)[number]) => boolean) => steps.findIndex(matches);
    const unbundle = at((step) => step.name === name);
    expect(steps[unbundle]?.run).toContain(".github/scripts/unbundle-wayland-client.sh");
    expect(unbundle).toBeGreaterThan(at((step) => step.name === "Locate the AppImage"));
    expect(unbundle).toBeLessThan(at((step) => step.name === "Check the AppImage for loose font files"));
    expect(unbundle).toBeLessThan(at((step) => step.uses?.startsWith("actions/upload-artifact") ?? false));
  });

  it("checks a run by hand's AppImage on every job but attach", () => {
    expect(runFor({ event_name: "workflow_dispatch" }).jobs).toEqual(["build", "smoke", "e2e"]);
  });

  it("gives only attach, which every check gates, the right to write", () => {
    expect(linux.permissions).toEqual({ contents: "read" });
    const writers = Object.entries(linux.jobs).filter(([, job]) => job.permissions?.contents === "write").map(([name]) => name);
    expect(writers).toEqual(["attach"]);
    expect(linux.jobs.attach.steps?.map((step) => step.uses).filter(Boolean)).toEqual(["actions/checkout@v7", "actions/download-artifact@v8"]);
  });

  it("builds release Lattice's AppImage with no updater artifacts, so there is nothing unsigned to publish", () => {
    const build = linux.jobs.build.steps?.find((step) => step.name === "Build the AppImage");
    const args = tauriBuildArguments(build?.run ?? "");
    const option = (name: string) => args.flatMap((arg, index) => (arg === name ? [args[index + 1]] : []));
    expect(option("--bundles")).toEqual(["appimage"]);
    const overrides = option("--config").map((config) => {
      const raw = config.trim().startsWith("{") ? config : read(config);
      return JSON.parse(raw) as { bundle?: { createUpdaterArtifacts?: boolean } };
    });
    const shipped = JSON.parse(read("src-tauri/tauri.conf.json")) as { bundle: { createUpdaterArtifacts: boolean } };
    expect(shipped.bundle.createUpdaterArtifacts).toBe(true);
    expect(overrides.reduce((on, override) => override.bundle?.createUpdaterArtifacts ?? on, shipped.bundle.createUpdaterArtifacts)).toBe(false);
    // tauri-action is what writes latest.json and uploads updater archives.
    const actions = Object.values(linux.jobs).flatMap((job) => job.steps ?? []).map((step) => step.uses ?? "");
    expect(actions.filter((uses) => uses.startsWith("tauri-apps/tauri-action"))).toEqual([]);
  });
});
