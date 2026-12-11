/**
 * The project tab's Agent light reads Synara's report of all the project's
 * conversations (`project-activity.ts`): each project's tab shows its own
 * Agent's state, never another project's (lattice#1090's ask for the
 * native app).
 *
 *   pnpm vitest run --config gpui/islands/vitest.config.ts
 */
import { describe, expect, it } from "vitest";
import { parseProjectAgentActivity } from "./project-activity";

const ROOT = "/Users/someone/Documents/thesis";

// As Synara's TaskCompletionNotifications posts it to the host window.
const report = (fields: Record<string, unknown>) => ({
  type: "synara:project-agent-activity",
  version: 1,
  workspaceRoot: ROOT,
  running: false,
  waiting: false,
  completedUnread: false,
  ...fields,
});

describe("parseProjectAgentActivity", () => {
  it("reads the frame's own project's report, each state as reported", () => {
    expect(parseProjectAgentActivity(report({ running: true }), ROOT)).toEqual({
      running: true,
      waiting: false,
      completedUnread: false,
    });
    expect(parseProjectAgentActivity(report({ waiting: true }), ROOT)).toEqual({
      running: false,
      waiting: true,
      completedUnread: false,
    });
    expect(parseProjectAgentActivity(report({ completedUnread: true }), ROOT)).toEqual({
      running: false,
      waiting: false,
      completedUnread: true,
    });
  });

  it("leaves another project's report to that project's tab", () => {
    expect(parseProjectAgentActivity(report({ workspaceRoot: "/Users/someone/Documents/grant", running: true }), ROOT)).toBeNull();
    expect(parseProjectAgentActivity(report({ running: true }), null)).toBeNull();
  });

  it("ignores other messages and another version of this one", () => {
    expect(parseProjectAgentActivity({ type: "synara:turn-activity", version: 1, workspaceRoot: ROOT, state: "running" }, ROOT)).toBeNull();
    expect(parseProjectAgentActivity(report({ version: 2 }), ROOT)).toBeNull();
    expect(parseProjectAgentActivity(report({ running: "yes" }), ROOT)).toBeNull();
    expect(parseProjectAgentActivity(null, ROOT)).toBeNull();
  });
});
