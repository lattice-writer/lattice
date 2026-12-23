/**
 * Intent: the approved engine plan's retries. A diagnostic's rebuild of one
 * document is never replaced or absorbed by another request.
 */
import { expect, it } from "vitest";
import { enqueueBuild, IDLE_QUEUE, type QueuedBuild } from "./build-queue";

const DOCUMENTS = ["main.tex", "cvpr/main_arxiv_zh.tex", "supplement.tex"];
const PROJECTS = ["/papers/a", "/papers/b"];

it("keeps every document's retry, in the order last asked, whatever else is asked (seeded)", () => {
  let seed = 0x1a771ce5;
  const below = (bound: number) => {
    seed ^= seed << 13;
    seed ^= seed >>> 17;
    seed ^= seed << 5;
    return (seed >>> 0) % bound;
  };
  for (let run = 0; run < 100; run += 1) {
    const queue: QueuedBuild = { ...IDLE_QUEUE };
    // Each document asked for, and the step that asked for it last.
    const asked = new Map<string, number>();
    let forced: boolean | null = null;
    for (let step = 0; step < 30; step += 1) {
      if (below(2)) {
        const document = { projectRoot: PROJECTS[below(2)], path: DOCUMENTS[below(3)], change: step };
        asked.set(`${document.projectRoot}:${document.path}`, step);
        enqueueBuild(queue, false, { document });
      } else {
        const force = below(2) === 1;
        forced = (forced ?? false) || force;
        enqueueBuild(queue, force, undefined);
      }
      const waiting = queue.exact.map(({ projectRoot, path, change }) => [`${projectRoot}:${path}`, change]);
      expect(waiting, `run ${run} step ${step}`).toEqual([...asked].sort((left, right) => left[1] - right[1]));
      expect(queue.force).toBe(forced);
    }
  }
  expect(IDLE_QUEUE.exact).toEqual([]);
});
