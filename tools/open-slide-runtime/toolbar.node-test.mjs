import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";
import { transform as transformTsx } from "esbuild";
import { transformOpenSlideToolbar } from "./toolbar-patch.mjs";

const CORE = "node_modules/@open-slide/core/";

/** Apply the toolbar patch to the pinned slide route, addressed as the runtime's dev server sees it. */
async function patchCore(transform, relative) {
  const source = await readFile(new URL(`./${CORE}${relative}`, import.meta.url), "utf8");
  return { source, transformed: transform(source, `/runtime/${CORE}${relative}?direct`) };
}

test("keeps the Open Slide title in bounds and shows connection status only as a warning", async () => {
  const { source, transformed } = await patchCore(transformOpenSlideToolbar, "src/app/routes/slide.tsx");
  // Since 2.1.0 upstream lays the toolbar out on a grid whose title column
  // shrinks, and names the icon-only Present button itself.
  assert.match(transformed, /grid-cols-\[auto_minmax\(0,1fr\)_auto\]/);
  assert.doesNotMatch(transformed, /md:absolute|md:inset-x-0/);
  assert.match(transformed, /<div data-lattice-present className="inline-flex items-stretch md:ml-1">/);
  assert.equal(transformed.match(/aria-label=\{t\.slide\.present\}/g)?.length, 1);
  assert.match(transformed, /<AgentConnectionWarning \/>/);
  // The warning sits after the view tabs and before the insert buttons the
  // cluster ends with, so a dropped connection never pushes Text, Shape and
  // Image out of their place at the cluster's end.
  assert.ok(transformed.indexOf("<AgentConnectionWarning />") < transformed.indexOf("<InsertToolbar />"));
  assert.ok(transformed.indexOf("</Tabs>") < transformed.indexOf("<AgentConnectionWarning />"));
  assert.match(transformed, /if \(connected\) return null/);
  // Upstream no longer ships the warning's copy, so the patch carries it.
  assert.doesNotMatch(transformed, /t\.slide\.agentDisconnected/);
  assert.match(transformed, /label: 'Live context disconnected'/);
  assert.match(transformed, /The agent can still edit deck files/);
  assert.match(transformed, /label: '页面上下文未同步'/);
  assert.match(transformed, /AGENT_DISCONNECTED_COPY\[t\.id\] \?\? AGENT_DISCONNECTED_COPY\.en/);
  assert.match(transformed, /const \{ slideId, selected, pendingCount, comments \} = useInspector\(\)/);
  assert.match(transformed, /pendingEdits: pendingCount > 0/);
  assert.match(transformed, /pendingComments: comments/);
  // Upstream's own agent dock keeps its 120-character selection preview.
  const reporter = transformed.slice(transformed.indexOf("function SelectionReporter() {"));
  assert.match(reporter, /slice\(0, 12_000\)/);
  assert.doesNotMatch(reporter, /slice\(0, 120\)/);
  assert.doesNotMatch(transformed, /AgentConnectedBadge|bg-emerald-500|t\.slide\.agentConnected/);
  // The narrow toolbar's More menu offers the comment mode too.
  assert.match(transformed, /<DropdownMenuRadioItem value="comment">\{t\.inspector\.commentMode\}/);
  assert.doesNotMatch(transformed, /value=\{active \? 'edit' : 'preview'\}/);
  // Embedded toolbar patches must preserve both beta.2 export paths and the
  // new editable export's command-menu action, rather than its old placeholder.
  assert.match(transformed, /onClick=\{exportPptx\}/);
  assert.match(transformed, /onClick=\{exportImagePptx\}/);
  assert.match(transformed, /onExportPptx: exportPptx/);
  assert.doesNotMatch(transformed, /pptxComingSoonTooltip/);
  assert.equal(transformOpenSlideToolbar(source, "/project/slides/talk/index.tsx"), null);
  await transformTsx(transformed, { loader: "tsx" });
});
