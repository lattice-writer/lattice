import assert from "node:assert/strict";
import { mkdtemp, readFile, rm, writeFile, mkdir } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import test from "node:test";
import { transform as transformTsx } from "esbuild";
import {
  PRESENT_BAR_BUTTONS,
  handlePresentBarRequest,
  presentBarHidden,
  readPresentBarHidden,
  writePresentBarHidden,
} from "./present-bar.mjs";
import { transformOpenSlidePresentBar } from "./present-bar-patch.mjs";

const CORE = "node_modules/@open-slide/core/";
const coreSource = (relative) => readFile(new URL(`./${CORE}${relative}`, import.meta.url), "utf8");
const runtimeId = (relative) => `/runtime/${CORE}${relative}?direct`;

async function withStateRoot(run) {
  const root = await mkdtemp(path.join(tmpdir(), "lattice-present-bar-"));
  try {
    await run(root);
  } finally {
    await rm(root, { recursive: true, force: true });
  }
}

test("shows every presenter-bar button until the writer hides one", () => {
  for (const stored of [undefined, null, [], {}, "fullscreen", [42]]) {
    assert.deepEqual(presentBarHidden(stored), []);
  }
});

test("hides only what the preference names, in bar order", () => {
  const stored = ["exit", "fullscreen", "fullscreen", "tachometer", "counter", 7];
  assert.deepEqual(presentBarHidden(stored), ["fullscreen", "exit"]);
  // A button this bar still draws but the preference does not mention stays
  // visible, which is what makes a runtime update that adds one show it.
  assert.deepEqual(presentBarHidden(["exit", "fullscreen"]).includes("laser"), false);
});

test("round-trips the preference through the state file, normalizing on the way in", () => withStateRoot(async (root) => {
  assert.deepEqual(await readPresentBarHidden(root), []);
  assert.deepEqual(await writePresentBarHidden(root, ["exit", "nonsense", "prev"]), ["prev", "exit"]);
  assert.deepEqual(await readPresentBarHidden(root), ["prev", "exit"]);
  // A later presentation reads the same file, so the writer's bar is unchanged.
  assert.deepEqual(await readPresentBarHidden(root), ["prev", "exit"]);
  assert.deepEqual(await writePresentBarHidden(root, []), []);
  assert.deepEqual(await readPresentBarHidden(root), []);
  const stored = JSON.parse(await readFile(path.join(root, "present-bar.json"), "utf8"));
  assert.deepEqual(stored, { hidden: [] });
}));

test("falls back to a whole bar when the state file is unreadable", () => withStateRoot(async (root) => {
  await mkdir(root, { recursive: true });
  await writeFile(path.join(root, "present-bar.json"), "{ not json");
  assert.deepEqual(await readPresentBarHidden(root), []);
  await writeFile(path.join(root, "present-bar.json"), JSON.stringify({ hidden: "fullscreen" }));
  assert.deepEqual(await readPresentBarHidden(root), []);
}));

/** A request and response pair good enough for the route's own branches. */
function routeCall({ method = "GET", body = "" } = {}) {
  const sent = {};
  const res = {
    writeHead(status, headers) {
      sent.status = status;
      sent.headers = headers;
      return res;
    },
    end(payload) {
      sent.body = payload ? JSON.parse(payload) : null;
      return res;
    },
  };
  async function* chunks() {
    if (body) yield Buffer.from(body);
  }
  const req = { method };
  if (method === "POST") req[Symbol.asyncIterator] = chunks;
  return { req, res, sent };
}

test("serves the preference, refusing what it cannot store", () => withStateRoot(async (root) => {
  const read = routeCall();
  assert.equal(await handlePresentBarRequest(read.req, read.res, "/__lattice/present-bar", root), true);
  assert.deepEqual([read.sent.status, read.sent.body], [200, { hidden: [] }]);

  const write = routeCall({ method: "POST", body: JSON.stringify({ hidden: ["exit", "nonsense"] }) });
  assert.equal(await handlePresentBarRequest(write.req, write.res, "/__lattice/present-bar", root), true);
  assert.deepEqual([write.sent.status, write.sent.body], [200, { hidden: ["exit"] }]);
  assert.deepEqual(await readPresentBarHidden(root), ["exit"]);

  const tooLarge = routeCall({ method: "POST", body: JSON.stringify({ hidden: ["x".repeat(8 * 1024)] }) });
  await handlePresentBarRequest(tooLarge.req, tooLarge.res, "/__lattice/present-bar", root);
  assert.equal(tooLarge.sent.status, 400);
  assert.deepEqual(await readPresentBarHidden(root), ["exit"]);

  const malformed = routeCall({ method: "POST", body: "{ hidden: " });
  await handlePresentBarRequest(malformed.req, malformed.res, "/__lattice/present-bar", root);
  assert.equal(malformed.sent.status, 400);

  const other = routeCall({ method: "DELETE" });
  await handlePresentBarRequest(other.req, other.res, "/__lattice/present-bar", root);
  assert.equal(other.sent.status, 405);

  // Every other path belongs to the rest of the runtime.
  const elsewhere = routeCall();
  assert.equal(
    await handlePresentBarRequest(elsewhere.req, elsewhere.res, "/__lattice/assets-used", root),
    false,
  );
}));

test("draws a guard for every button the preference can hide, and no others", async () => {
  const source = await coreSource("src/app/components/present/control-bar.tsx");
  const patched = transformOpenSlidePresentBar(source, runtimeId("src/app/components/present/control-bar.tsx"));
  assert.notEqual(patched, source);
  await transformTsx(patched, { loader: "tsx", jsx: "automatic" });
  const barButtons = [...patched.matchAll(/^ {10}id: '([a-z]+)',$/gm)].map((match) => match[1]);
  // The counter and the elapsed clock are not buttons, so they are always
  // drawn and can never be hidden; every other entry is a button the
  // preference knows by the same id.
  const buttonIds = barButtons.filter((id) => !["counter", "clock"].includes(id));
  assert.deepEqual(buttonIds, PRESENT_BAR_BUTTONS);
  assert.match(patched, /filter\(\(entry\) => bar\.shows\(entry\.id\)\)/);
  assert.match(patched, /label=\{t\.present\.customizeAria\}/);
  // The narrow bar hides the same ids it shares with the wide one.
  for (const id of ["prev", "next", "overview"]) {
    assert.match(patched, new RegExp(`\\{bar\\.shows\\('${id}'\\) && \\(\\n\\s+<MobileBarButton`), id);
  }
  assert.match(patched, /\{allowExit && bar\.shows\('exit'\) && \(/);
  assert.match(patched, /<PresentBarChecklist/);
  for (const hiddenId of PRESENT_BAR_BUTTONS) {
    assert.match(patched, new RegExp(`: '${hiddenId}',`), `${hiddenId} is named in the bar`);
  }
});

test("keeps the checklist keyboard-operable and says how to get the bar back", async () => {
  const source = await coreSource("src/app/components/present/control-bar.tsx");
  const patched = transformOpenSlidePresentBar(source, runtimeId("src/app/components/present/control-bar.tsx"));
  for (const key of ["ArrowDown", "ArrowUp", "Home", "End"]) {
    assert.match(patched, new RegExp(`case '${key}':`), key);
  }
  assert.match(patched, /role="checkbox"/);
  assert.match(patched, /aria-checked=\{!hidden\.includes\(id\)\}/);
  assert.match(patched, /t\.present\.showAll/);
  assert.match(patched, /t\.present\.customizeHint/);
  // A row is a tick, the control's glyph and its name in the writer's language,
  // inside a popup with a surface of its own, or it reads as a bare checkbox.
  assert.match(patched, /<span className="flex-1 truncate">\{name\}<\/span>/);
  assert.match(patched, /\{glyph\}/);
  assert.match(patched, /bg-\[#101012\]\/95/);
  assert.match(patched, /absolute right-0 bottom-full/);
  assert.match(patched, /const barGlyphs: Record<string, React\.ReactNode> = \{/);
  assert.match(patched, /event\.preventDefault\(\);\n[ ]{4}event\.stopPropagation\(\);\n[ ]{4}items\[index\]\?\.focus\(\);/);
  // Escape closes the checklist instead of leaving the presentation, whatever
  // has focus: the list listens in window's capture phase, ahead of the deck.
  assert.match(patched, /window\.addEventListener\('keydown', onKey, true\)/);
  assert.match(patched, /if \(event\.key === 'Escape'\) \{\n\s+event\.preventDefault\(\);\n\s+event\.stopImmediatePropagation\(\);\n\s+onCloseRef\.current\(\);/);
  // A press outside the entry and its list closes it, so an overlay a bar
  // button opens never has its keys eaten by a list still listening.
  assert.match(patched, /window\.addEventListener\('pointerdown', onPointer, true\)/);
  assert.equal(patched.match(/data-lattice-present-customize=""/g)?.length, 2);
  // Focus going back to the wide entry opens its tooltip, which eats the next Escape.
  assert.doesNotMatch(patched, /parentElement\?\.querySelector\('button'\)\?\.focus\(\)/);
});

test("stops every key the projection answers while the checklist is open", async () => {
  const source = await coreSource("src/app/components/present/control-bar.tsx");
  const patched = transformOpenSlidePresentBar(source, runtimeId("src/app/components/present/control-bar.tsx"));
  const deckKeys = /const DECK_KEYS = \[([^\]]*)\]/.exec(patched)?.[1] ?? "";
  // The projection's own key predicates, read from Open Slide, so a key it
  // learns to page on fails here instead of paging behind an open list.
  const keys = await coreSource("src/app/lib/keys.ts");
  const pagingKeys = [...keys.matchAll(/e\.key === '([^']+)'/g)].map((match) => match[1]);
  assert.ok(pagingKeys.includes("ArrowRight") && pagingKeys.includes("PageUp"));
  for (const key of [...pagingKeys, "Home", "End"]) {
    assert.ok(deckKeys.includes(`'${key}'`), `${key} reaches the deck`);
  }
});

test("keeps the narrow bar hittable while its checklist is open", async () => {
  const source = await coreSource("src/app/components/present/control-bar.tsx");
  const patched = transformOpenSlidePresentBar(source, runtimeId("src/app/components/present/control-bar.tsx"));
  assert.match(
    patched,
    /data-lattice-present-bar-narrow=""\n\s+className=\{cn\(\n\s+'flex w-fit max-w-\[calc\(100vw-1\.5rem\)\] md:hidden',\n\s+barShown \? 'pointer-events-auto'/,
  );
  // Neither bar's hit testing follows the auto-hiding chrome alone any more.
  assert.doesNotMatch(patched, /visible \? 'pointer-events-auto'/);
  // A ticked box reads on the dark popup in either appearance, not on --brand,
  // which Lattice maps to a near-white accent in light.
  assert.match(patched, /'border-transparent bg-white text-\[#101012\]'/);
  assert.match(patched, /fullscreen: t\.present\.fullscreenName,/);
});

test("gives every checklist row its control's own glyph", async () => {
  const source = await coreSource("src/app/components/present/control-bar.tsx");
  const patched = transformOpenSlidePresentBar(source, runtimeId("src/app/components/present/control-bar.tsx"));
  const glyphs = [...patched.matchAll(/^ {4}([a-z]+): (?:windowed \? )?<[A-Z][a-zA-Z0-9]* /gm)].map((match) => match[1]);
  assert.deepEqual(glyphs, PRESENT_BAR_BUTTONS);
});

test("names the bar's copy in every catalog, so no locale loses the entry", async () => {
  for (const locale of ["en", "es", "ja", "zh-cn", "zh-tw"]) {
    const source = await coreSource(`src/locale/${locale}.ts`);
    const patched = transformOpenSlidePresentBar(source, runtimeId(`src/locale/${locale}.ts`));
    await transformTsx(patched, { loader: "ts" });
    for (const key of ["customizeAria", "customizeTitle", "showAll", "customizeHint", "fullscreenName"]) {
      assert.match(patched, new RegExp(`^ {4}${key}: '`, "m"), `${locale} ${key}`);
    }
  }
  const zh = transformOpenSlidePresentBar(
    await coreSource("src/locale/zh-cn.ts"),
    runtimeId("src/locale/zh-cn.ts"),
  );
  assert.match(zh, /customizeAria: '自定义工具栏'/);
  assert.match(zh, /customizeTitle: '工具栏按钮'/);
  assert.match(zh, /showAll: '全部显示'/);
  assert.match(zh, /fullscreenName: '全屏'/);
  assert.match(zh, /customizeHint: '按 Esc 关闭此列表，再按一次退出演示。隐藏的按钮都可以在这里重新显示。'/);
  const types = transformOpenSlidePresentBar(await coreSource("src/locale/types.ts"), runtimeId("src/locale/types.ts"));
  for (const key of ["customizeAria", "customizeTitle", "showAll", "customizeHint", "fullscreenName"]) {
    assert.match(types, new RegExp(`^ {4}${key}: string;$`, "m"), key);
  }
});

test("fails loudly when Open Slide's presenter bar moves", () => {
  const controlBar = "src/app/components/present/control-bar.tsx";
  assert.throws(
    () => transformOpenSlidePresentBar("const nothing = true;\n", runtimeId(controlBar)),
    /presenter bar/,
  );
  assert.equal(
    transformOpenSlidePresentBar("const nothing = true;\n", runtimeId("src/app/routes/slide.tsx")),
    null,
  );
});
