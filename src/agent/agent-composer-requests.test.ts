// @vitest-environment jsdom
import { act, renderHook } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import type { AgentComposerPromptMessage } from "./agent-composer-prompt";
import { useComposerRequests, useSendComposerRequests } from "./agent-composer-requests";

// The captain's ask: notes saved before the Agent's surface is up are not lost ("消息排队，不丢").
it("sends every waiting request to the Agent's composer once, and none from the Git page", () => {
  const send = vi.fn<(message: AgentComposerPromptMessage) => void>();
  const view = renderHook(({ surface }) => {
    const [requests, receive, take] = useComposerRequests();
    useSendComposerRequests(requests, take, send, { surface, projectRoot: "/paper" });
    return receive;
  }, { initialProps: { surface: "git" } });
  act(() => {
    view.result.current({ kind: "revise-annotations", annotations: [1], words: [] });
    view.result.current({ kind: "revise-annotations", annotations: [2], words: [] });
  });
  expect(send).not.toHaveBeenCalled();
  view.rerender({ surface: "agent" });
  view.rerender({ surface: "agent" });
  expect(send.mock.calls.map(([message]) => message.text)).toEqual(["Revise from annotation 1", "Revise from annotation 2"]);
});
