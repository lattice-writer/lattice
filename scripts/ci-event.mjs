/**
 * What the run itself asks of the CI tier, apart from the files that changed
 * (scripts/ci-tier.mjs): the kind of event, a request for every job, and when
 * a CI-local trailer may stand for a macOS job.
 */

/**
 * Whether a CI-local trailer may stand for macOS jobs in this run. Never on a
 * tag, which checks the release for real, nor in a full run, nor on a push to
 * main, which builds to save the compile cache: those run the hosted macOS
 * jobs whatever the message carries.
 */
export function trailerHonoured({ full, ref, mainPush = false }) {
  return !full && !mainPush && !ref.startsWith("refs/tags/");
}

/**
 * Whether the macOS WebKit benchmark is skipped. A tag's run and a full run
 * always run it; anything else skips it unless the change touches its tooling (or the
 * trailer does not cover it). A push to main is not special here: it builds to
 * save caches and has no business measuring the frozen classic app.
 */
export function webkitSkip({ full, ref, cover, covered, needsWebkit }) {
  return trailerHonoured({ full, ref }) && (cover ? covered : !needsWebkit);
}

export const PLATFORMS = ["macos", "linux", "windows"];

/** Whether the head commit or the branch's open pull request asks for every job. */
export function wantsFull(message, labels = []) {
  return /^CI:\s*full\s*$/im.test(message) || labels.includes("ci:full");
}

/**
 * What a workflow event asks of the tier, from the event name, the ref and the
 * pull request's draft flag: `draft` runs nothing, `main` is a push to main
 * (every build and unit test, no e2e), `pull` is a ready pull request;
 * GPUI's Linux job stays off both, and anything else is a tag or a dispatch.
 */
export function eventKind({ event, ref, draft = false }) {
  if (event === "pull_request") return draft ? "draft" : "pull";
  if (event === "push" && ref === "refs/heads/main") return "main";
  return "other";
}
