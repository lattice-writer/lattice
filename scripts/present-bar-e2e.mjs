// Click-through for the presenter bar's per-button visibility, on the real
// Open Slide runtime the deck windows load (lattice-core spawns the same
// server.mjs). It proves what a unit test cannot: that a button the writer
// unticks is gone from the bar, that the rest stay centred, and that both are
// still true after the runtime is relaunched from a cold Vite cache — the
// preference lives in the state root, not in the webview's per-origin storage.
//
// Run on a machine with the runtime installed (tools/open-slide-runtime) and
// Playwright's WebKit: `pnpm exec playwright-core install webkit`, then
//   node scripts/present-bar-e2e.mjs --out /tmp/present-bar-shots
// It opens its own loopback runtime over a scratch project and never touches a
// user project, so it is safe beside a running app. Not part of `pnpm test`:
// it needs a browser, and the runtime's CI job has none.

import { spawn } from "node:child_process";
import { cp, mkdtemp, readFile, rm, mkdir } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { setTimeout as delay } from "node:timers/promises";
import { webkit } from "playwright-core";

const projectRoot = fileURLToPath(new URL("..", import.meta.url));
const runtimeRoot = path.join(projectRoot, "tools/open-slide-runtime");
const deck = "understanding-attention";
const VIEWPORT = { width: 1440, height: 900 };
const LABELS = {
  customize: "自定义工具栏",
  fullscreen: "进入全屏",
  // Checklist rows drop the keyboard hint the bar's tooltips carry.
  laser: "激光笔",
  laserButton: "激光笔 (L)",
  showAll: "全部显示",
};

const args = process.argv.slice(2);
const outIndex = args.indexOf("--out");
const shotsDir = outIndex >= 0 ? path.resolve(args[outIndex + 1]) : path.join(tmpdir(), "present-bar-shots");

function check(condition, message) {
  if (!condition) throw new Error(message);
}

/** Start the runtime over `workspace`, as the host does, and wait for its handshake. */
async function startRuntime({ workspace, cache, state }) {
  const child = spawn(process.execPath, [path.join(runtimeRoot, "server.mjs")], {
    env: {
      ...process.env,
      OPEN_SLIDE_SHADOW_ROOT: workspace,
      OPEN_SLIDE_CACHE_ROOT: cache,
      OPEN_SLIDE_STATE_ROOT: state,
      OPEN_SLIDE_CONTROL_TOKEN: "present-bar-e2e-control",
      NODE_OPTIONS: "--max-old-space-size=1024",
    },
    stdio: ["ignore", "pipe", "pipe"],
    detached: true,
  });
  let stderr = "";
  child.stderr.on("data", (chunk) => {
    stderr += chunk;
  });
  const ready = await new Promise((resolve, reject) => {
    let stdout = "";
    const timer = setTimeout(() => reject(new Error(`runtime did not start:\n${stderr}`)), 120_000);
    child.stdout.on("data", (chunk) => {
      stdout += chunk;
      const line = stdout.split("\n")[0];
      if (!line?.includes('"ready":true')) return;
      clearTimeout(timer);
      resolve(JSON.parse(line));
    });
    child.once("exit", (code) => {
      clearTimeout(timer);
      reject(new Error(`runtime exited ${code}:\n${stderr}`));
    });
  });
  return {
    ...ready,
    stop: async () => {
      try {
        process.kill(-child.pid, "SIGTERM");
      } catch {
        child.kill("SIGTERM");
      }
      await delay(500);
    },
  };
}

async function enterPresentation(page, runtime, locale, theme) {
  const url = `http://127.0.0.1:${runtime.port}/__lattice/bootstrap?token=${runtime.sessionToken}` +
    `&locale=${locale}&theme=${theme}&next=%2Fs%2F${deck}`;
  await page.goto(url, { waitUntil: "domcontentloaded" });
  const present = page.locator(`button[aria-label="演示"]`).first();
  await present.waitFor({ timeout: 180_000 });
  // Enter is the editor's own shortcut for presenting in a window, which keeps
  // the browser out of the fullscreen API and the bar where the writer sees it.
  await page.evaluate(() => document.activeElement?.blur?.());
  await page.keyboard.press("Enter");
  await page.locator("[data-lattice-present-bar]").waitFor({ state: "attached", timeout: 60_000 });
  // The bar reveals itself when the pointer comes near the bottom of the slide.
  await page.mouse.move(VIEWPORT.width / 2, VIEWPORT.height - 6);
  await page.waitForFunction(
    () => {
      const bar = document.querySelector("[data-lattice-present-bar]");
      return bar !== null && getComputedStyle(bar).pointerEvents === "auto";
    },
    undefined,
    { timeout: 30_000 },
  );
  await delay(500);
}

async function barButtons(page) {
  return page.evaluate(() => {
    const bar = document.querySelector("[data-lattice-present-bar]");
    if (!bar) return null;
    const buttons = [...bar.querySelectorAll("button")];
    const boxes = buttons.map((button) => button.getBoundingClientRect());
    const left = Math.min(...boxes.map((box) => box.left));
    const right = Math.max(...boxes.map((box) => box.right));
    return {
      labels: buttons.map((button) => button.getAttribute("aria-label")),
      // The pill's own box, which is what a leftover gap would stretch.
      pill: (() => {
        const box = bar.getBoundingClientRect();
        return { left: box.left, width: box.width };
      })(),
      firstButtonLeft: left,
      centre: (left + right) / 2,
      height: Math.max(...boxes.map((box) => box.height)),
      viewport: window.innerWidth,
    };
  });
}

async function expectCentred(page, when) {
  const bar = await barButtons(page);
  check(bar !== null, `${when}: no visible presenter bar`);
  check(
    Math.abs(bar.centre - bar.viewport / 2) <= 1.5,
    `${when}: the bar is off centre at ${bar.centre} of ${bar.viewport}`,
  );
  check(Math.abs(bar.height - 32) <= 1, `${when}: the bar's controls are ${bar.height}px tall`);
  return bar;
}

/** The bar's own "03 / 08", which moves only when the deck does. */
async function slideCounter(page) {
  return page.evaluate(() => {
    const bar = document.querySelector("[data-lattice-present-bar]");
    if (!bar) return null;
    return (
      [...bar.querySelectorAll("span")]
        .map((span) => span.textContent.trim())
        .find((text) => /^\d+\s*\/\s*\d+$/.test(text)) ?? null
    );
  });
}

async function expectChecklistInView(page, when) {
  const panel = await page.evaluate(() => {
    const group = document.querySelector('[data-lattice-present-bar] [role="group"]');
    if (!group) return null;
    const box = group.getBoundingClientRect();
    const bar = document.querySelector("[data-lattice-present-bar]").getBoundingClientRect();
    return { top: box.top, bottom: box.bottom, left: box.left, right: box.right, barTop: bar.top, width: window.innerWidth, height: window.innerHeight };
  });
  check(panel !== null, `${when}: no checklist`);
  check(panel.top >= 0 && panel.bottom <= panel.height, `${when}: the checklist is cut off vertically`);
  check(panel.left >= 0 && panel.right <= panel.width, `${when}: the checklist is cut off horizontally`);
  check(panel.bottom <= panel.barTop, `${when}: the checklist overlaps the bar`);
}

// Both bars carry the entry, and only one is drawn at a time; the wide one is
// the bar this click-through exercises.
const wideBar = (page) => page.locator("[data-lattice-present-bar]");
const checklistRows = (page) => wideBar(page).locator('[role="group"] [role="checkbox"]');

async function openChecklist(page) {
  // Keyboard only, as a writer who never uses the mouse would: focus the entry
  // that opens it, then press Enter.
  await wideBar(page).locator(`button[aria-label="${LABELS.customize}"]`).focus();
  await page.keyboard.press("Enter");
  await checklistRows(page).first().waitFor({ timeout: 10_000 });
}

async function toggleByKeyboard(page, label) {
  const row = checklistRows(page).filter({ hasText: label }).first();
  await row.focus();
  await page.keyboard.press("Space");
}

async function shoot(page, name) {
  await page.screenshot({ path: path.join(shotsDir, `${name}.png`) });
  console.log(`shot ${name}`);
}

async function main() {
  await mkdir(shotsDir, { recursive: true });
  const scratch = await mkdtemp(path.join(tmpdir(), "lattice-present-bar-e2e-"));
  const workspace = path.join(scratch, "workspace");
  const state = path.join(scratch, "state");
  const bundler = await webkit.launch();
  let runtime;
  try {
    await mkdir(path.join(workspace, "slides"), { recursive: true });
    await cp(
      path.join(projectRoot, "src-tauri/templates/tutorial/slides", deck),
      path.join(workspace, "slides", deck),
      { recursive: true },
    );

    runtime = await startRuntime({ workspace, cache: path.join(scratch, "vite-1"), state });

    const light = await bundler.newContext({ viewport: VIEWPORT, locale: "zh-CN" });
    const page = await light.newPage();
    await enterPresentation(page, runtime, "zh-CN", "light");
    let bar = await expectCentred(page, "as drawn");
    check(bar.labels.includes(LABELS.fullscreen), "the fullscreen button starts out drawn");
    check(bar.labels.includes(LABELS.laserButton), "the laser button starts out drawn");
    await shoot(page, "light-bar");
    const pillBefore = bar.pill.width;

    await openChecklist(page);
    // The deck's own keys (arrows, Home, End) move the checklist's focus, never
    // the slide behind it.
    const beforeArrows = await slideCounter(page);
    for (const key of ["ArrowDown", "ArrowDown", "ArrowUp", "End", "Home"]) await page.keyboard.press(key);
    check(
      (await slideCounter(page)) === beforeArrows,
      "the checklist's arrow keys moved the deck",
    );
    const checked = await wideBar(page).locator('[role="checkbox"][aria-checked="true"]').count();
    check(checked >= 8, `the checklist starts with its buttons ticked, saw ${checked}`);
    await expectChecklistInView(page, "as opened");
    await shoot(page, "light-checklist");

    await toggleByKeyboard(page, LABELS.laser);
    await toggleByKeyboard(page, LABELS.fullscreen);
    await page.keyboard.press("Escape");
    check(
      (await page.locator(`button[aria-label="${LABELS.fullscreen}"]`).count()) === 0,
      "the hidden fullscreen button is still drawn",
    );
    check(
      (await page.locator(`button[aria-label="${LABELS.laserButton}"]`).count()) === 0,
      "the hidden laser button is still drawn",
    );
    bar = await expectCentred(page, "with two hidden");
    check(
      !bar.labels.includes(LABELS.fullscreen) && !bar.labels.includes(LABELS.laserButton),
      "the bar still lists a hidden button",
    );
    await shoot(page, "light-two-hidden");
    // Two 32 px buttons and their gaps have to leave the pill, or a hidden
    // button would still be holding its place.
    check(
      pillBefore - bar.pill.width >= 64,
      `the pill only narrowed by ${pillBefore - bar.pill.width}px with two buttons hidden`,
    );
    check(
      Math.abs(bar.firstButtonLeft - bar.pill.left - 8) <= 1,
      "the bar's padding grew, so a hidden button left a gap",
    );
    const stored = JSON.parse(await readFile(path.join(state, "present-bar.json"), "utf8"));
    check(
      JSON.stringify(stored.hidden.slice().sort()) === JSON.stringify(["fullscreen", "laser"]),
      `the preference on disk is ${JSON.stringify(stored)}`,
    );
    await light.close();

    // A relaunch: a new runtime process and a cold Vite cache, the same state
    // root. The hidden buttons must still be gone.
    await runtime.stop();
    runtime = await startRuntime({ workspace, cache: path.join(scratch, "vite-2"), state });
    const relaunched = await bundler.newContext({ viewport: VIEWPORT, locale: "zh-CN" });
    const again = await relaunched.newPage();
    await enterPresentation(again, runtime, "zh-CN", "light");
    check(
      (await again.locator(`button[aria-label="${LABELS.fullscreen}"]`).count()) === 0,
      "the fullscreen button came back after a relaunch",
    );
    bar = await expectCentred(again, "after a relaunch");
    check(!bar.labels.includes(LABELS.fullscreen), "the relaunched bar lists fullscreen");
    await shoot(again, "relaunch-two-hidden");

    const dark = await bundler.newContext({ viewport: VIEWPORT, locale: "zh-CN" });
    const night = await dark.newPage();
    await enterPresentation(night, runtime, "zh-CN", "dark");
    await expectCentred(night, "dark, with two hidden");
    await shoot(night, "dark-two-hidden");
    await openChecklist(night);
    await shoot(night, "dark-checklist");
    // Show all by keyboard, with focus off the rows: Space must not page the deck.
    const beforeShowAll = await slideCounter(night);
    await wideBar(night).locator("button", { hasText: LABELS.showAll }).first().focus();
    await night.keyboard.press("Space");
    check((await slideCounter(night)) === beforeShowAll, "Space on Show all also turned the page");
    await night.keyboard.press("Escape");
    check(
      (await night.locator(`button[aria-label="${LABELS.fullscreen}"]`).count()) === 1,
      "Show all did not restore the fullscreen button",
    );
    await expectCentred(night, "dark, restored");
    await shoot(night, "dark-bar");
    const restored = JSON.parse(await readFile(path.join(state, "present-bar.json"), "utf8"));
    check(restored.hidden.length === 0, `Show all left ${JSON.stringify(restored)}`);
    await dark.close();
    await relaunched.close();
    console.log(`screenshots in ${shotsDir}`);
  } finally {
    await bundler.close().catch(() => undefined);
    await runtime?.stop();
    await rm(scratch, { recursive: true, force: true });
  }
}

await main();
