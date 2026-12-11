/**
 * What `pnpm ci:local`, `--headless` and `--windowed` each run and when each
 * may print the CI-local trailer, split out of scripts/ci-local.mjs so the
 * three can be tested against one stage list.
 *
 * The rule that holds in every case: `--windowed` prints the trailer only
 * after running the windowed stages on a clean tree whose headless pass is
 * recorded with that same trailer, on the binary the record names; and a
 * record is written only for a tree that was clean before the stages and is
 * the same tree after them.
 */
import { FULL, formatTrailer } from "./ci-local-select.mjs";
import { noWindows, refusal } from "./lib/no-windows.mjs";

/** The stages that open windows. */
export const WINDOWED = new Set(["gpui-main", "gpui-e2e", "webkit-bench"]);
export const HEADLESS_SKIP = "opens windows; --headless";

/** The stages one mode runs, from the whole run's list; `lock` wraps a windowed stage in the in-app lock. */
export function modeStages(stages, mode, lock) {
  return stages
    .filter((stage) => mode !== "windowed" || WINDOWED.has(stage.name))
    .map((stage) => {
      if (!WINDOWED.has(stage.name) || stage.skip) return stage;
      if (mode === "headless") return { name: stage.name, skip: HEADLESS_SKIP };
      return stage.locksItself ? stage : lock(stage);
    });
}

/** Whether any windowed stage will really run (not skipped), in the whole run's list. */
export function windowedLeft(stages) {
  return stages.some((stage) => WINDOWED.has(stage.name) && !stage.skip);
}

/** What a pass covers, as the trailer records it; the same for all three modes. */
export function coverFor(tier, needs, regate) {
  return regate
    ? { ...regate.cover, regate: regate.gate.slice(0, 9) }
    : { rust: tier.jobs.rust, gpui: tier.jobs.gpui, e2e: needs.e2e && (needs.e2e.full ? FULL : needs.e2e.modules), webkit: needs.webkit };
}

export const trailerFor = (tree, cover) => formatTrailer(tree, cover);

/**
 * What a passing run does at its end. `start` and `end` are the tree before the
 * stages and after them, with whether the working tree was clean then.
 * "record": --headless writes its record; "trailer": print the trailer;
 * "commit": nothing to name yet; "moved": the tree changed during the run, so
 * no trailer or record names what was checked.
 */
export function finish({ mode, left, start, end }) {
  if (mode === "headless" && left) {
    if (!start.clean || !end.clean) return "commit";
    return start.tree === end.tree ? "record" : "moved";
  }
  if (!end.clean) return "commit";
  if (mode === "windowed" && (!start.clean || start.tree !== end.tree)) return "moved";
  return "trailer";
}

/** What to do for the windowed stages and the trailer while the switch is on: a record and its binary hold where they were made, unless the headless pass's handover folder is taken with --from. */
export const MAC_MINI_STEP = "the windowed stages and the CI-local trailer need a run on the Mac mini: pnpm ci:local there, or --headless and then --windowed in one checkout on that Mac, or --windowed --from <the handover folder this Mac's --headless left>";

/**
 * What a machine's no-windows switch (scripts/lib/no-windows.mjs) does to a run:
 * `--windowed` is refused before any stage, since it exists to open windows and
 * must not turn into a full build under its light reservation; a whole run
 * becomes `--headless`.
 */
export function noWindowsGate({ headless, windowed }, env = process.env) {
  if (!noWindows(env)) return { headless };
  if (windowed) return { headless, refusal: `${refusal("ci:local --windowed")}; ${MAC_MINI_STEP}` };
  if (headless) return { headless };
  return { headless: true, note: "ci:local: this computer's no-windows switch is on (scripts/lib/no-windows.mjs), so this runs as --headless: no stage opens a window, and the windowed stages go to the Mac mini" };
}
