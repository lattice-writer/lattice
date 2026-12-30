/**
 * What the window asks the Agent's composer for (`agent:deck-request`): Open
 * Slide's Ask AI, Apply comments and Draft a deck, and the notes on a picture
 * or HTML block (`annotations/rounds/panel_handoff.rs`). They are held above
 * the surface, so one that arrives with the page's first open reaches the
 * Agent once it is up, and each is sent once.
 */
import { useCallback, useEffect, useReducer } from "react";
import { annotationsComposerPrompt, openSlideComposerPrompt, type AgentComposerPromptMessage } from "./agent-composer-prompt";
import type { OpenSlideAgentRequest } from "../editor/presentation/open-slide-agent-request";

type Request = OpenSlideAgentRequest | { kind: "revise-annotations"; annotations: number[]; words: string[] };

/** A request, numbered so a repeat is a new one. */
export type ComposerRequest = { request: Request; nonce: number };

type Queue = { waiting: ComposerRequest[]; count: number };

function reduce(queue: Queue, action: { received: Request } | { taken: number }): Queue {
  if ("taken" in action) return { ...queue, waiting: queue.waiting.filter(({ nonce }) => nonce > action.taken) };
  const count = queue.count + 1;
  return { count, waiting: [...queue.waiting, { request: action.received, nonce: count }] };
}

export function useComposerRequests(): [readonly ComposerRequest[], (payload: unknown) => void, (through: number) => void] {
  const [queue, dispatch] = useReducer(reduce, { waiting: [], count: 0 });
  const receive = useCallback((payload: unknown) => {
    const request = payload as Request | null;
    if (request && typeof request.kind === "string") dispatch({ received: request });
  }, []);
  const take = useCallback((through: number) => dispatch({ taken: through }), []);
  return [queue.waiting, receive, take];
}

/**
 * Hand the waiting requests to the composer. A request taken is not sent again
 * (another project's Agent, a rebuilt surface).
 */
export function useSendComposerRequests(
  requests: readonly ComposerRequest[],
  take: (through: number) => void,
  send: (message: AgentComposerPromptMessage) => void,
  opened: { surface: string; projectRoot: string },
): void {
  const { surface, projectRoot } = opened;
  useEffect(() => {
    const last = requests.at(-1);
    if (!last || surface !== "agent") return;
    for (const { request } of requests) {
      send(request.kind === "revise-annotations"
        ? annotationsComposerPrompt(request, projectRoot)
        : openSlideComposerPrompt(request, projectRoot));
    }
    take(last.nonce);
  }, [projectRoot, requests, send, surface, take]);
}
