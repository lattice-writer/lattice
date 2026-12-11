import { act, renderHook } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import {
  LATTICE_PROJECT_HISTORY,
  SYNARA_THREAD_TITLES,
  type AgentHistoryMessage,
} from "../agent/synara-runtime";
import { useAgentCheckpoints } from "./use-agent-checkpoints";

const THREADS = ["thread-1", "thread-2"] as const;
const TITLES = ["Alpha chat", "Renamed chat"] as const;

const snapshot = (thread: string, title: string): AgentHistoryMessage => ({
  type: LATTICE_PROJECT_HISTORY,
  activeThreadId: thread,
  entries: [{
    id: `cp-${thread}`, label: "Agent: Edit", timestamp: "2026-08-07T10:00:00.000Z", threadId: thread,
    threadTitle: title, turnId: `turn-${thread}`, turnCount: 1, checkpointRef: `ref-${thread}`,
    files: [{ path: "main.tex", kind: "modified", additions: 1, deletions: 0 }],
  }],
});

// Every list of titles: each known chat absent or named with either title,
// beside a chat the drawer has never seen.
const titleLists: AgentHistoryMessage[] = [undefined, ...TITLES].flatMap((first) => (
  [undefined, ...TITLES].map((second): AgentHistoryMessage => ({
    type: SYNARA_THREAD_TITLES,
    version: 1,
    titles: [
      ...(first ? [{ threadId: THREADS[0], title: first }] : []),
      ...(second ? [{ threadId: THREADS[1], title: second }] : []),
      { threadId: "thread-unseen", title: "Never opened" },
    ],
  }))
));
const alphabet: AgentHistoryMessage[] = [
  ...THREADS.flatMap((thread) => TITLES.map((title) => snapshot(thread, title))),
  ...titleLists,
];

function sequences(length: number): AgentHistoryMessage[][] {
  if (length === 0) return [[]];
  return sequences(length - 1).flatMap((prefix) => alphabet.map((message) => [...prefix, message]));
}

/** What the drawer must show: each opened chat's row, titled by the last message that named it. */
function expected(messages: AgentHistoryMessage[]) {
  const titleOf = new Map<string, string>();
  const opened = new Set<string>();
  let active: string | null = null;
  for (const message of messages) {
    if (message.type === LATTICE_PROJECT_HISTORY) {
      active = message.activeThreadId;
      opened.add(active);
      titleOf.set(active, message.entries[0]!.threadTitle);
    } else {
      for (const { threadId, title } of message.titles) titleOf.set(threadId, title);
    }
  }
  return THREADS.filter((thread) => opened.has(thread)).map((thread) => ({
    id: `cp-${thread}`, threadId: thread, threadTitle: titleOf.get(thread), restoreAvailable: thread === active,
  }));
}

describe("useAgentCheckpoints", () => {
  // Rule: every kept checkpoint row shows the title from the last message that
  // named its chat, in any order of snapshots and chat-title lists, and a
  // title list changes nothing else. Bounded check: every sequence of up to
  // three messages over two chats, two titles and every title list.
  it("titles each chat's rows from the last message that named it, in any order", () => {
    const noop = { current: () => undefined };
    const cases = [1, 2, 3].flatMap(sequences);
    for (const messages of cases) {
      const { result, unmount } = renderHook(() => useAgentCheckpoints({
        project: null,
        projectRef: { current: null },
        autoBuildModeRef: { current: "manual" },
        compileRef: { current: async () => undefined },
        onExternalEdits: noop,
        postMessage: () => undefined,
      }));
      for (const message of messages) act(() => result.current.handleHistory(message));
      const rows = result.current.historyItems
        .map(({ id, threadId, threadTitle, restoreAvailable }) => ({ id, threadId, threadTitle, restoreAvailable }))
        .sort((left, right) => left.threadId!.localeCompare(right.threadId!));
      expect(rows, JSON.stringify(messages)).toEqual(expected(messages));
      unmount();
    }
    expect(cases).toHaveLength(alphabet.length + alphabet.length ** 2 + alphabet.length ** 3);
  }, 60_000);
});
