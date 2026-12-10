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
// Pass `--runtime src-tauri/presentation-runtime` after
// `node scripts/prepare-presentation-runtime.mjs` to drive the pruned tree the
// apps actually ship instead of the development install.
// It opens its own loopback runtime over a scratch project and never touches a
// user project, so it is safe beside a running app. Not part of `pnpm test`:
// it needs a browser, and the runtime's CI job has none.

import { spawn } from "node:child_process";
import { cp, mkdtemp, readFile, rm, mkdir, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { setTimeout as delay } from "node:timers/promises";
import { webkit } from "playwright-core";
import { refuseWhenNoWindows } from "./lib/no-windows.mjs";

const projectRoot = fileURLToPath(new URL("..", import.meta.url));
const deck = "understanding-attention";
const VIEWPORT = { width: 1440, height: 900 };
// Below Tailwind's md breakpoint (768 px) the player draws its narrow bar,
// which hides itself 2.2 s after it was revealed.
const NARROW_VIEWPORT = { width: 640, height: 800 };
const LABELS = {
  customize: "自定义工具栏",
  fullscreen: "进入全屏",
  // The checklist names the fullscreen control by what it is, not by what it
  // would do from the deck's current state.
  fullscreenRow: "全屏",
  // Checklist rows drop the keyboard hint the bar's tooltips carry.
  laser: "激光笔",
  laserButton: "激光笔 (L)",
  showAll: "全部显示",
};

const args = process.argv.slice(2);
const outIndex = args.indexOf("--out");
const shotsDir = outIndex >= 0 ? path.resolve(args[outIndex + 1]) : path.join(tmpdir(), "present-bar-shots");
// `--only <part of a regression's name>` runs just the matching regressions.
const onlyIndex = args.indexOf("--only");
const onlyRegression = onlyIndex >= 0 ? args[onlyIndex + 1] : null;
const runtimeIndex = args.indexOf("--runtime");
const runtimeRoot = path.resolve(
  projectRoot,
  runtimeIndex >= 0 ? args[runtimeIndex + 1] : "tools/open-slide-runtime",
);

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

async function enterPresentation(page, runtime, locale, theme, { narrow = false } = {}) {
  const url = `http://127.0.0.1:${runtime.port}/__lattice/bootstrap?token=${runtime.sessionToken}` +
    `&locale=${locale}&theme=${theme}&next=%2Fs%2F${deck}`;
  await page.goto(url, { waitUntil: "domcontentloaded" });
  const present = page.locator(`button[aria-label="演示"]`).first();
  await present.waitFor({ state: "attached", timeout: 180_000 });
  // Enter is the editor's own shortcut for presenting in a window, which keeps
  // the browser out of the fullscreen API and the bar where the writer sees it.
  await page.evaluate(() => document.activeElement?.blur?.());
  await page.keyboard.press("Enter");
  await page.locator("[data-lattice-present-bar]").waitFor({ state: "attached", timeout: 60_000 });
  // The narrow bar shows itself on entry for 2.2 s; the caller acts inside
  // that window or, on purpose, after it.
  if (narrow) {
    await narrowEntry(page).waitFor({ timeout: 10_000 });
    // :visible holds through the 360 ms reveal, while the bar still moves.
    await page.waitForFunction(
      (label) => {
        const entry = [...document.querySelectorAll(`button[aria-label="${label}"]`)].find(
          (button) => button.offsetParent !== null,
        );
        const wrapper = entry?.closest("[data-state]");
        return wrapper?.dataset.state === "visible" && wrapper.getAnimations({ subtree: true }).length === 0;
      },
      LABELS.customize,
      { timeout: 10_000 },
    );
    return;
  }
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

// The narrow bar's controls, found by being drawn rather than by a hook of
// ours, so the same lookups run against a runtime from before this check.
const narrowEntry = (page) => page.locator(`button[aria-label="${LABELS.customize}"]:visible`).first();
const openRows = (page) => page.locator('[role="group"] [role="checkbox"]:visible');
const openList = (page) => page.locator('[role="group"]:visible');
const presenting = (page) =>
  page.evaluate(() => document.querySelector("[data-lattice-present-bar]") !== null);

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

/**
 * What a writer actually sees: a popup with a surface of its own, above the
 * entry that opened it, named the way the bar's controls are, with contrast
 * measured rather than eyeballed. Colours resolve through a canvas because the
 * editor's stylesheet writes them as oklab().
 */
async function checklistAppearance(page, when) {
  const look = await page.evaluate((customizeLabel) => {
    const canvas = document.createElement("canvas");
    canvas.width = 1;
    canvas.height = 1;
    const context = canvas.getContext("2d", { willReadFrequently: true });
    // Painted in order, so a translucent colour composites over what is under it.
    const paint = (...colors) => {
      context.clearRect(0, 0, 1, 1);
      for (const color of colors) {
        context.fillStyle = color;
        context.fillRect(0, 0, 1, 1);
      }
      const [r, g, b] = context.getImageData(0, 0, 1, 1).data;
      return [r, g, b];
    };
    const luminance = ([r, g, b]) => {
      const channel = (value) => {
        const scaled = value / 255;
        return scaled <= 0.03928 ? scaled / 12.92 : ((scaled + 0.055) / 1.055) ** 2.4;
      };
      return 0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b);
    };
    const ratio = (a, b) => {
      const [light, dark] = [luminance(a), luminance(b)].sort((x, y) => y - x);
      return (light + 0.05) / (dark + 0.05);
    };
    const alpha = (color) => {
      const match = color.match(/\/\s*([\d.]+)\s*\)/);
      return match ? Number(match[1]) : 1;
    };

    const panel = document.querySelector("[data-lattice-present-bar] [role='group']");
    const gear = document.querySelector(`[data-lattice-present-bar] button[aria-label="${customizeLabel}"]`);
    const row = panel.querySelector("[role='checkbox']");
    // The unticked box is the one that has to read against the surface; every
    // row starts ticked, so fall back to a ticked row's ring when none is off.
    const unticked = panel.querySelector("[role='checkbox'][aria-checked='false']") ?? row;
    const tick = unticked.querySelector("span");
    const glyph = row.querySelectorAll("span")[1];
    const hint = panel.querySelector("p:last-of-type");
    // A white slide is the worst case for white text on the popup, and the one
    // the previous light-rendered checklist disappeared into.
    const worstCaseBase = "#ffffff";
    const panelStyle = getComputedStyle(panel);
    const surface = paint(worstCaseBase, panelStyle.backgroundColor);
    const text = paint(worstCaseBase, panelStyle.backgroundColor, getComputedStyle(row).color);
    const glyphInk = paint(worstCaseBase, panelStyle.backgroundColor, getComputedStyle(glyph).color);
    const tickBorder = paint(worstCaseBase, panelStyle.backgroundColor, getComputedStyle(tick).borderTopColor);
    // A ticked box: its fill against the popup, and the tick against its fill.
    const tickedBox = panel.querySelector("[role='checkbox'][aria-checked='true'] span");
    const tickedFill = paint(worstCaseBase, panelStyle.backgroundColor, getComputedStyle(tickedBox).backgroundColor);
    const tickMark = paint(
      worstCaseBase,
      panelStyle.backgroundColor,
      getComputedStyle(tickedBox).backgroundColor,
      getComputedStyle(tickedBox.querySelector("svg")).color,
    );
    return {
      anyUnticked: panel.querySelector("[role='checkbox'][aria-checked='false']") !== null,
      panelAlpha: alpha(panelStyle.backgroundColor),
      shadow: panelStyle.boxShadow,
      panel: panel.getBoundingClientRect().toJSON(),
      gear: gear.getBoundingClientRect().toJSON(),
      names: [...panel.querySelectorAll("[role='checkbox']")].map((item) => item.textContent.trim()),
      glyphRows: [...panel.querySelectorAll("[role='checkbox']")].filter((item) => item.querySelectorAll("span").length >= 3).length,
      textContrast: ratio(text, surface),
      glyphContrast: ratio(glyphInk, surface),
      tickContrast: ratio(tickBorder, surface),
      tickedBoxContrast: ratio(tickedFill, surface),
      tickMarkContrast: ratio(tickMark, tickedFill),
      hintContrast: ratio(paint(worstCaseBase, panelStyle.backgroundColor, getComputedStyle(hint).color), surface),
      surfaceContrast: ratio(surface, paint(worstCaseBase)),
    };
  }, LABELS.customize);
  check(look.names.every((name) => name.length > 0), `${when}: a checklist row has no name`);
  check(look.glyphRows === look.names.length, `${when}: ${look.glyphRows} of ${look.names.length} rows carry a glyph`);
  check(look.panelAlpha >= 0.9, `${when}: the checklist surface is ${look.panelAlpha} opaque`);
  check(look.shadow !== "none", `${when}: the checklist has no shadow`);
  check(
    Math.abs(look.panel.right - look.gear.right) <= 2,
    `${when}: the checklist is not aligned to its entry (${look.panel.right} vs ${look.gear.right})`,
  );
  check(look.panel.bottom <= look.gear.top, `${when}: the checklist is not above its entry`);
  check(look.textContrast >= 4.5, `${when}: checklist text contrast is ${look.textContrast.toFixed(2)}:1`);
  check(look.hintContrast >= 4.5, `${when}: checklist hint contrast is ${look.hintContrast.toFixed(2)}:1`);
  if (look.anyUnticked) {
    check(look.tickContrast >= 3, `${when}: the unticked box contrast is ${look.tickContrast.toFixed(2)}:1`);
  }
  console.log(
    `${when} checklist over a white slide: surface ${look.surfaceContrast.toFixed(2)}:1, ` +
      `text ${look.textContrast.toFixed(2)}:1, glyph ${look.glyphContrast.toFixed(2)}:1, ` +
      `ticked box ${look.tickedBoxContrast.toFixed(2)}:1, tick on box ${look.tickMarkContrast.toFixed(2)}:1, ` +
      `unticked box ${look.anyUnticked ? `${look.tickContrast.toFixed(2)}:1` : "n/a (all ticked)"}, ` +
      `panel alpha ${look.panelAlpha}`,
  );
  console.log(`  rows: ${look.names.join(" / ")}`);
  console.log(
    `  panel rect x ${Math.round(look.panel.left)} y ${Math.round(look.panel.top)} ` +
      `w ${Math.round(look.panel.width)} h ${Math.round(look.panel.height)}`,
  );
  // Reported together, so one run shows every way the rows read wrong.
  const unreadable = [
    !look.names.includes(LABELS.fullscreenRow) && `the fullscreen row is not named ${LABELS.fullscreenRow}`,
    look.tickMarkContrast < 3 && `the tick reads at ${look.tickMarkContrast.toFixed(2)}:1 on its box`,
    look.tickedBoxContrast < 3 && `the ticked box reads at ${look.tickedBoxContrast.toFixed(2)}:1 on the popup`,
  ].filter(Boolean);
  check(unreadable.length === 0, `${when}: ${unreadable.join("; ")}`);
  return look;
}

/** Whether `predicate` comes true within `timeout`, without throwing. */
async function settles(page, predicate, arg, timeout = 3_000) {
  try {
    await page.waitForFunction(predicate, arg, { timeout, polling: 100 });
    return true;
  } catch {
    return false;
  }
}

/**
 * A real pointer click at the middle of what `locator` draws. Playwright's own
 * click waits until the target takes pointer events, which would hide exactly
 * the click-through these checks are for.
 */
async function clickAt(page, locator) {
  const box = await locator.boundingBox();
  check(box !== null, "nothing to click");
  await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
}

/**
 * The keys the projection pages on (player.tsx: isForwardKey, isBackwardKey,
 * Home, End), pressed one at a time so a key that pages and a key that pages
 * back cannot cancel out. Up, Down, Home and End walk the list when it has
 * focus, so they count only where they would otherwise reach the deck.
 */
async function expectDeckKeysSwallowed(page, when, keys) {
  const before = await slideCounter(page);
  for (const key of keys) {
    await page.keyboard.press(key);
    await delay(150);
    const after = await slideCounter(page);
    check(after === before, `${when}: ${key} paged the deck from ${before} to ${after}`);
    check((await openList(page).count()) === 1, `${when}: ${key} closed the list`);
  }
}

/** Move the deck with the list closed, by the keys a presenter would use. */
async function goToSlide(page, slide) {
  await page.keyboard.press(slide === 1 ? "Home" : "End");
  // The whole "01 / 02", not any span: the total alone also reads "02".
  const want = String(slide).padStart(2, "0");
  for (let tries = 0; tries < 50; tries += 1) {
    if ((await slideCounter(page))?.startsWith(`${want} `)) return;
    await delay(100);
  }
  throw new Error(`the deck did not reach slide ${want}, the counter reads ${await slideCounter(page)}`);
}

/**
 * Forward keys on the first slide and backward keys on the last, so every key
 * pressed could actually move the two-slide deck if it got through.
 */
async function expectDeckKeysSwallowedBothWays(page, when, open, { forward, backward }) {
  for (const [slide, keys] of [
    [1, forward],
    [2, backward],
  ]) {
    await goToSlide(page, slide);
    await open();
    await expectDeckKeysSwallowed(page, `${when}, slide ${slide}`, keys);
    await page.keyboard.press("Escape");
    await openList(page).waitFor({ state: "detached", timeout: 3_000 });
  }
}

async function readHidden(state) {
  try {
    return JSON.parse(await readFile(path.join(state, "present-bar.json"), "utf8")).hidden;
  } catch {
    return null;
  }
}

/** Esc closes the open list and keeps the deck up; the next Esc leaves. */
async function expectEscOrder(page, when) {
  check((await openList(page).count()) === 1, `${when}: the list was not open before Esc`);
  await page.keyboard.press("Escape");
  check(
    await settles(page, () => document.querySelectorAll('[role="group"] [role="checkbox"]').length === 0),
    `${when}: the first Esc left the list open`,
  );
  check(await presenting(page), `${when}: the first Esc left the presentation instead of closing the list`);
  await page.keyboard.press("Escape");
  check(
    await settles(page, () => document.querySelector("[data-lattice-present-bar]") === null, undefined, 5_000),
    `${when}: the second Esc did not leave the presentation`,
  );
}

async function openNarrowByKeyboard(page) {
  await narrowEntry(page).focus();
  await page.keyboard.press("Enter");
  await openRows(page).first().waitFor({ timeout: 5_000 });
}

async function openNarrowByMouse(page) {
  await clickAt(page, narrowEntry(page));
  await openRows(page).first().waitFor({ timeout: 5_000 });
}

/**
 * The checklist's failures from the v0.20.7 checklist (LATA-155), each in a
 * presentation of its own so one regression cannot hide the next: they run to
 * the end and are reported together.
 */
const REGRESSIONS = [
  {
    name: "wide: deck keys with the list open",
    run: async (page) => {
      await expectDeckKeysSwallowedBothWays(page, "focus in the list", () => openChecklist(page), {
        forward: ["ArrowRight", "PageDown"],
        backward: ["ArrowLeft", "PageUp"],
      });
      // A mouse click leaves WebKit's focus on the body, where the deck's own
      // window listener hears every key.
      const openAndClick = async () => {
        await openChecklist(page);
        await clickAt(page, openRows(page).filter({ hasText: LABELS.laser }).first());
      };
      await expectDeckKeysSwallowedBothWays(page, "after a click in the list", openAndClick, {
        forward: ["ArrowRight", "PageDown", "ArrowDown", "Space", "End"],
        backward: ["ArrowLeft", "PageUp", "ArrowUp", "Home"],
      });
    },
  },
  {
    name: "narrow: deck keys with the list open",
    narrow: true,
    run: (page) =>
      expectDeckKeysSwallowedBothWays(page, "focus in the list", () => openNarrowByKeyboard(page), {
        forward: ["ArrowRight", "PageDown"],
        backward: ["ArrowLeft", "PageUp"],
      }),
  },
  {
    name: "narrow: a row clicked 3 s after the bar appeared",
    narrow: true,
    run: async (page, { state }) => {
      await openNarrowByMouse(page);
      // Past the narrow bar's 2.2 s show timer.
      await delay(3_000);
      const row = openRows(page).filter({ hasText: LABELS.laser }).first();
      check((await row.getAttribute("aria-checked")) === "true", "the laser row starts ticked");
      await clickAt(page, row);
      check(
        await settles(
          page,
          (name) =>
            [...document.querySelectorAll('[role="group"] [role="checkbox"]')].some(
              (item) => item.textContent.trim() === name && item.getAttribute("aria-checked") === "false",
            ),
          LABELS.laser,
        ),
        "the late click did not untick the laser row",
      );
      let hidden = null;
      for (let tries = 0; tries < 20 && !hidden?.includes("laser"); tries += 1) {
        await delay(150);
        hidden = await readHidden(state);
      }
      check(hidden?.includes("laser"), `the late click saved ${JSON.stringify(hidden)}`);
      check((await openList(page).count()) === 1, "the list closed under the late click");
      await shoot(page, "narrow-late-click");
    },
  },
  { name: "wide: Esc order from keyboard focus", run: (page) => openChecklist(page).then(() => expectEscOrder(page, "keyboard")) },
  {
    name: "wide: Esc order after a click in the list",
    run: async (page) => {
      await clickAt(page, wideBar(page).locator(`button[aria-label="${LABELS.customize}"]`));
      await checklistRows(page).first().waitFor({ timeout: 5_000 });
      await clickAt(page, checklistRows(page).filter({ hasText: LABELS.laser }).first());
      await expectEscOrder(page, "after a click");
    },
  },
  {
    name: "narrow: Esc order from keyboard focus",
    narrow: true,
    run: (page) => openNarrowByKeyboard(page).then(() => expectEscOrder(page, "keyboard")),
  },
  {
    name: "narrow: Esc order after a click in the list",
    narrow: true,
    run: async (page) => {
      await openNarrowByMouse(page);
      await clickAt(page, openRows(page).filter({ hasText: LABELS.laser }).first());
      await expectEscOrder(page, "after a click");
    },
  },
];

async function runRegressions(bundler, runtime, state) {
  const failures = [];
  await mkdir(state, { recursive: true });
  for (const regression of REGRESSIONS.filter((item) => !onlyRegression || item.name.includes(onlyRegression))) {
    await writeFile(path.join(state, "present-bar.json"), JSON.stringify({ hidden: [] }));
    const context = await bundler.newContext({
      viewport: regression.narrow ? NARROW_VIEWPORT : VIEWPORT,
      locale: "zh-CN",
    });
    const page = await context.newPage();
    try {
      await enterPresentation(page, runtime, "zh-CN", "light", { narrow: regression.narrow });
      await regression.run(page, { state });
      console.log(`PASS ${regression.name}`);
    } catch (error) {
      failures.push(`${regression.name}: ${error.message}`);
      console.log(`FAIL ${regression.name}: ${error.message}`);
      await page.screenshot({ path: path.join(shotsDir, `fail-${regression.name.replace(/\W+/g, "-")}.png`) }).catch(() => undefined);
    } finally {
      await context.close();
    }
  }
  return failures;
}

async function shoot(page, name) {
  await page.screenshot({ path: path.join(shotsDir, `${name}.png`) });
  console.log(`shot ${name}`);
}

async function main() {
  refuseWhenNoWindows("present-bar-e2e");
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
    const failures = await runRegressions(bundler, runtime, state);
    if (onlyRegression) {
      check(failures.length === 0, `${failures.length} regression check(s) failed:\n  ${failures.join("\n  ")}`);
      return;
    }
    await rm(path.join(state, "present-bar.json"), { force: true });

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
    await checklistAppearance(page, "light");
    await shoot(page, "light-checklist");

    await toggleByKeyboard(page, LABELS.laser);
    await toggleByKeyboard(page, LABELS.fullscreenRow);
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
    await checklistAppearance(night, "dark");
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
    check(failures.length === 0, `${failures.length} regression check(s) failed:\n  ${failures.join("\n  ")}`);
  } finally {
    await bundler.close().catch(() => undefined);
    await runtime?.stop();
    await rm(scratch, { recursive: true, force: true });
  }
}

await main();
