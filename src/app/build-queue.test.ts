/**
 * Intent: the approved engine plan's retries. A diagnostic's rebuild of one
 * document is never replaced or absorbed by another request.
 */
import { expect, it } from "vitest";
import { enqueueBuild, IDLE_QUEUE, takeExact, type QueuedBuild } from "./build-queue";

const DOCUMENTS = ["main.tex", "cvpr/main_arxiv_zh.tex", "supplement.tex"];
const PROJECTS = ["/papers/a", "/papers/b"];

it("hands out every document's retry once, in the order last asked, whatever else is asked (seeded)", () => {
  let seed = 0x1a771ce5;
  const below = (bound: number) => {
    seed ^= seed << 13;
    seed ^= seed >>> 17;
    seed ^= seed << 5;
    return (seed >>> 0) % bound;
  };
  for (let run = 0; run < 100; run += 1) {
    const queue: QueuedBuild = { ...IDLE_QUEUE };
    // The rule, apart from the queue: a request (an undo is one too) goes to
    // the back, replacing its document's; the front is built first.
    let owed: [string, number][] = [];
    let forced: boolean | null = null;
    for (let step = 0; step < 30; step += 1) {
      const action = below(3);
      if (action === 2) {
        const taken = takeExact(queue);
        expect(taken && [`${taken.projectRoot}:${taken.path}`, taken.change], `run ${run} step ${step}`).toEqual(owed.shift() ?? null);
      } else if (action === 1) {
        const document = { projectRoot: PROJECTS[below(2)], path: DOCUMENTS[below(3)], change: step };
        const key = `${document.projectRoot}:${document.path}`;
        owed = [...owed.filter(([other]) => other !== key), [key, step]];
        enqueueBuild(queue, false, { document });
      } else {
        const force = below(2) === 1;
        forced = (forced ?? false) || force;
        enqueueBuild(queue, force, undefined);
      }
      const waiting = queue.exact.map(({ projectRoot, path, change }) => [`${projectRoot}:${path}`, change]);
      expect(waiting, `run ${run} step ${step}`).toEqual(owed);
      expect(queue.force).toBe(forced);
    }
  }
  expect(IDLE_QUEUE.exact).toEqual([]);
});
