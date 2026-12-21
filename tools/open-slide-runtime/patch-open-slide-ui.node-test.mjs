import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";
import { transform as transformTsx } from "esbuild";
import { isBlockedRoute } from "./route-match.mjs";
import { transformOpenSlideEditorStyles } from "./editor-styles.mjs";
import { transformOpenSlideSaveFeedback } from "./save-feedback-patch.mjs";
import { transformOpenSlideUpdateCheck } from "./update-check-patch.mjs";
import { openSlideAliases } from "./vite-aliases.mjs";

const CORE = "node_modules/@open-slide/core/";

/** Apply one Lattice patch to a pinned Open Slide module, addressed as the runtime's dev server sees it. */
async function patchCore(transform, relative) {
  const source = await readFile(new URL(`./${CORE}${relative}`, import.meta.url), "utf8");
  return { source, transformed: transform(source, `/runtime/${CORE}${relative}?direct`) };
}

test("only reports a save after every Open Slide edit succeeds", async () => {
  const [bar, card, inspector, design] = await Promise.all([
    "inspector/save-bar.tsx",
    "panel/save-card.tsx",
    "inspector/inspector-provider.tsx",
    "style-panel/design-provider.tsx",
  ].map((file) => patchCore(transformOpenSlideSaveFeedback, `src/app/components/${file}`)));
  assert.match(bar.transformed, /await Promise\.all\(tasks\);/);
  assert.doesNotMatch(bar.transformed, /Promise\.all\(tasks\)\.catch/);
  assert.match(card.transformed, /data-lattice-save-card/);
  assert.match(card.transformed, /try \{\s*await onSave\(\);\s*setJustSaved\(true\);\s*\} catch \{/);
  assert.equal(inspector.transformed, null);
  assert.match(inspector.source, /if \(hasBufferedOps\(pendingRef\.current\)\) \{\s*throw new Error\(commitFailureRef\.current/);
  assert.match(design.transformed, /const commit = useCallback\(async \(\) => \{\s*const error = await write\(\);\s*if \(error\) throw new Error\(error\);/);
  assert.equal(transformOpenSlideSaveFeedback(bar.source, "/project/save-bar.tsx"), null);
  await Promise.all([bar, card, design]
    .map(({ transformed }) => transformTsx(transformed, { loader: "tsx" })));
});

test("never checks npm for, or offers, an Open Slide update", async () => {
  const [hook, app] = await Promise.all([
    patchCore(transformOpenSlideUpdateCheck, "src/app/lib/use-update.ts"),
    patchCore(transformOpenSlideUpdateCheck, "src/app/app.tsx"),
  ]);
  assert.match(hook.source, /void checkForUpdate\(\);/);
  assert.doesNotMatch(hook.transformed, /void (?:checkForUpdate|showWhatsNewAfterUpdate|resumeRunningUpdate)\(\)/);
  assert.match(app.source, /<WhatsNewDialog \/>/);
  assert.doesNotMatch(app.transformed, /WhatsNewDialog/);
  assert.equal(transformOpenSlideUpdateCheck(hook.source, "/project/use-update.ts"), null);
  assert.throws(
    () => transformOpenSlideUpdateCheck("changed", "/runtime/node_modules/@open-slide/core/src/app/lib/use-update.ts"),
    /update check contract changed/,
  );
  await Promise.all([hook, app].map(({ transformed }) => transformTsx(transformed, { loader: "tsx" })));
});

// Vite's connect router mounts upstream's handlers case-insensitively and on a
// prefix followed by the end of the path, "/" or ".", so those spellings must
// be refused as well.
test("blocks Open Slide's update routes under every spelling its router accepts", () => {
  for (const path of ["/__update-check", "/__Update-Check", "/__update-package/", "/__release-notes/x", "/__RELEASE-NOTES.json"]) {
    assert.equal(isBlockedRoute(path), true, path);
  }
  for (const path of ["/__update-checker", "/__comments", "/s/talk", "/__lattice/events"]) {
    assert.equal(isBlockedRoute(path), false, path);
  }
});

test("draws the third list level of speaker notes with a round marker", () => {
  const styles = transformOpenSlideEditorStyles("@import \"@fontsource-variable/geist\"; \"Geist Variable\"", `/runtime/${CORE}src/app/styles.css`);
  assert.match(styles, /\.md :is\(ul, ol\) :is\(ul, ol\) ul \{\s*list-style-type: disc;/);
});

test("keeps Open Slide's `@` alias whether it hands over a list or a map", () => {
  const list = [{ find: "@", replacement: "/core/src/app" }];
  assert.deepEqual(openSlideAliases(list), list);
  assert.deepEqual(openSlideAliases({ "@": "/core/src/app" }), list);
  assert.deepEqual(openSlideAliases(undefined), []);
});
