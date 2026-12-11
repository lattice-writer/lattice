import { describe, expect, it } from "vitest";
import { judgeAgentNotice } from "./linux-e2e.mjs";

// The notices as bibliography_guard/linux.rs words them.
const NO_BWRAP = "The built-in agent runs without its sandbox because bubblewrap (bwrap) is not installed. Lattice puts back any change the agent makes to bibliography (.bib) files when a turn ends and asks you before keeping one. To restore the sandbox, install bubblewrap with your system's package manager.";
const RESTRICTED = "The built-in agent runs without its sandbox because this system does not let bubblewrap start one (unprivileged user namespaces are restricted). Lattice puts back any change the agent makes to bibliography (.bib) files when a turn ends and asks you before keeping one. To restore the sandbox, allow unprivileged user namespaces; on Ubuntu 24.04 that means the AppArmor setting kernel.apparmor_restrict_unprivileged_userns, or a profile that lets /usr/bin/bwrap use them.";

// Intent: LATT-282 linux-agent: the Linux e2e proves the Agent panel names
// what to install or change, per machine it is set up on.
describe("the Linux e2e's Agent check", () => {
  it.each([
    ["any", ""], ["any", NO_BWRAP], ["sandbox", ""], ["bubblewrap", NO_BWRAP], ["apparmor", RESTRICTED],
  ])("accepts what %s expects: %j", (kind, reason) => {
    expect(judgeAgentNotice(reason, kind)).toMatch(/^ok: /);
  });

  it.each([
    ["sandbox", NO_BWRAP], ["bubblewrap", ""], ["apparmor", ""], ["apparmor", NO_BWRAP], ["bubblewrap", RESTRICTED], ["any", "The Agent is off."],
  ])("rejects what %s does not expect: %j", (kind, reason) => {
    expect(() => judgeAgentNotice(reason, kind)).toThrow();
  });

  it("rejects an expectation it does not know", () => {
    expect(() => judgeAgentNotice("", "toString")).toThrow(/Unknown expectation/);
  });
});
