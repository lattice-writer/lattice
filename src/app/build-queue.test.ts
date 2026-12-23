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
    let retries: string[] = [];
    let forced: boolean | null = null;
    for (let step = 0; step < 30; step += 1) {
      if (below(2)) {
        const document = { projectRoot: PROJECTS[below(2)], path: DOCUMENTS[below(3)] };
        const key = `${document.projectRoot}:${document.path}`;
        retries = [...retries.filter((other) => other !== key), key];
        enqueueBuild(queue, false, { document });
      } else {
        const force = below(2) === 1;
        forced = (forced ?? false) || force;
        enqueueBuild(queue, force, undefined);
      }
      expect(queue.exact.map(({ projectRoot, path }) => `${projectRoot}:${path}`), `run ${run} step ${step}`).toEqual(retries);
      expect(queue.force).toBe(forced);
    }
  }
  expect(IDLE_QUEUE.exact).toEqual([]);
});
