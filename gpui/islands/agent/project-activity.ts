// What the Agent is doing across all of one project's conversations, as
// Synara's frame reports it for the project tab's light. The frame posts
// `synara:project-agent-activity` on load and on every change, shown or
// hidden (Synara's `latticeProjectActivity.ts`): the field names are that
// wire contract. A plain module, with nothing that needs the app's
// transforms, so its test runs in Node.

export const SYNARA_PROJECT_AGENT_ACTIVITY = "synara:project-agent-activity";

export type ProjectAgentActivity = {
  /** A conversation's turn is under way. */
  running: boolean;
  /** A conversation waits on the writer's approval or answer. */
  waiting: boolean;
  /** A conversation finished and the writer has not looked at it since. */
  completedUnread: boolean;
};

/**
 * The report for the frame's own project, `frameRoot`, or null for anything
 * else: another message, another version, or another project's report.
 */
export function parseProjectAgentActivity(value: unknown, frameRoot: string | null): ProjectAgentActivity | null {
  if (typeof value !== "object" || value === null) return null;
  const report = value as Record<string, unknown>;
  if (report.type !== SYNARA_PROJECT_AGENT_ACTIVITY || report.version !== 1) return null;
  if (!frameRoot || report.workspaceRoot !== frameRoot) return null;
  const { running, waiting, completedUnread } = report;
  if (typeof running !== "boolean" || typeof waiting !== "boolean" || typeof completedUnread !== "boolean") return null;
  return { running, waiting, completedUnread };
}
