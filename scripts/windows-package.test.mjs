import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, describe, expect, it } from "vitest";
import { parse } from "yaml";
import { checkWindowsPackage, releaseSource, windowsAssetNames } from "./lib/windows-package.mjs";
import { sha256, projectRoot } from "./lib/util.mjs";

const repository = "leo1oel/lattice";
const sha = "a".repeat(40);
const tagPush = () => ({ GITHUB_REPOSITORY: repository, GITHUB_EVENT_NAME: "push", GITHUB_REF_TYPE: "tag",
  GITHUB_REF_NAME: "v1.2.3", GITHUB_SHA: sha });
let scratch;
afterEach(() => { if (scratch) rmSync(scratch, { recursive: true, force: true }); });

describe("experimental Windows release publication", () => {
  it("accepts only an upstream release tag push", () => {
    expect(releaseSource(tagPush(), repository)).toEqual({ tag: "v1.2.3", version: "1.2.3", sha });
    for (const patch of [{ GITHUB_EVENT_NAME: "pull_request" }, { GITHUB_EVENT_NAME: "workflow_dispatch" },
      { GITHUB_REF_TYPE: "branch" }, { GITHUB_REPOSITORY: "someone/fork" }, { GITHUB_REF_NAME: "main" },
      { GITHUB_REF_NAME: "v../../latest.json" }, { GITHUB_SHA: "not-a-commit" }]) {
      expect(() => releaseSource({ ...tagPush(), ...patch }, repository)).toThrow();
    }
    expect(() => releaseSource(tagPush(), "someone/fork")).toThrow();
    const moved = "lattice-writer/lattice";
    expect(releaseSource({ ...tagPush(), GITHUB_REPOSITORY: moved }, moved)).toEqual({ tag: "v1.2.3", version: "1.2.3", sha });
    expect(() => releaseSource({ ...tagPush(), GITHUB_REPOSITORY: moved }, repository)).toThrow();
    expect(() => releaseSource({}, repository)).toThrow();
  });

  it("rejects mismatched provenance and a modified installer before an upload", () => {
    scratch = mkdtempSync(join(tmpdir(), "windows-package-test-"));
    const names = windowsAssetNames("1.2.3");
    const bytes = Buffer.from("MZ test executable");
    const info = { version: "1.2.3", sourceCommit: sha, target: "x86_64-pc-windows-msvc", sha256: sha256(bytes),
      experimental: true, agentAvailable: true, autoUpdate: false, unsigned: true };
    writeFileSync(join(scratch, names.installer), bytes);
    writeFileSync(join(scratch, names.checksum), `${info.sha256}  ${names.installer}\n`);
    writeFileSync(join(scratch, names.metadata), JSON.stringify(info));
    writeFileSync(join(scratch, names.instructions), "unsigned build; SmartScreen may warn");
    expect(checkWindowsPackage(scratch, { version: "1.2.3", sha })).toEqual(names);
    expect(() => checkWindowsPackage(scratch, { version: "1.2.3", sha: "b".repeat(40) })).toThrow(/provenance/);
    writeFileSync(join(scratch, names.installer), "MZ modified installer");
    expect(() => checkWindowsPackage(scratch, { version: "1.2.3", sha })).toThrow(/checksum/);
    expect(() => windowsAssetNames("../../latest.json")).toThrow();
  });

  it("keeps the build read-only and publishes only its checked artifact in a separate job", () => {
    const workflow = parse(readFileSync(join(projectRoot, ".github/workflows/windows-installer.yml"), "utf8"));
    expect(workflow.permissions).toEqual({ contents: "read" });
    expect(workflow.jobs.attach.permissions).toEqual({ contents: "write", actions: "read" });
    expect(workflow.jobs.attach.needs).toBe("build");
    expect(workflow.on.pull_request_target).toBeUndefined();
    // This builds only for a release or by hand; pull requests run ci.yml and gpui.yml.
    expect(workflow.on.pull_request).toBeUndefined();
    const steps = workflow.jobs.build.steps;
    const check = steps.findIndex((step) => step.run?.includes("check-windows-install.ps1"));
    const upload = steps.findIndex((step) => step.id === "package");
    expect(check).toBeGreaterThan(0);
    expect(upload).toBeGreaterThan(check);
    expect(steps[upload].if).toBeUndefined(); // default success(), not always()
    expect(workflow.on.push.tags).toEqual(["v*"]);
    expect(workflow.on.workflow_run).toBeUndefined();
    expect(workflow.jobs.attach.steps[0].with.ref).toBe("${{ github.workflow_sha }}");
    expect(workflow.jobs.attach.steps.find((step) => step.uses?.startsWith("actions/download-artifact")).with["artifact-ids"])
      .toBe("${{ needs.build.outputs.artifact-id }}");
  });
});
