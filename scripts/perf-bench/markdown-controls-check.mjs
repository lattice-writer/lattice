/**
 * The visual Markdown editor's browser checks, run with the layout checks
 * (`pnpm perf:bench --layout --only <name>`): jsdom lays nothing out, so only
 * a browser shows whether the block controls clear the heading rail and the
 * source pane, and only WebKit where it keeps a caret set in hidden text.
 */

export const MARKDOWN_BLOCK_CONTROLS_LANES = {
  name: "markdown-block-controls-lanes",
  description: "large.md in a ~830px Preview with its heading rail, then in Split: every hovered block's Add block below and grip are clear of the rail and of the source pane, and a press on either lands on it.",
  query: { largeMarkdownBytes: 30_000 },
  width: 1180,
  height: 900,
  async run(driver) {
    await driver.openFile("large.md");
    for (const view of ["Preview", "Split"]) {
      await driver.selectView(view);
      await driver.rect(".lx-md-surface");
      if (view === "Preview") await driver.rect(".lx-md-editor .visual-heading-rail-nav");
      // The rail used to share the controls' margin, so a hover there drew
      // the controls under its ticks; in Split the margin was narrower than
      // the controls and the source pane covered Add block below.
      const blocks = await driver.evaluate(`[...document.querySelectorAll(".lx-md-surface > :is(h1, h2, p, table, .tableWrapper)")]
        .map((block) => block.getBoundingClientRect())
        .filter((rect) => rect.top > 100 && rect.top < innerHeight - 60)
        .slice(0, 6)
        .map((rect) => ({ x: rect.left + 12, y: rect.top + 6 }))`);
      if (blocks.length < 3) throw new Error(`only ${blocks.length} blocks of large.md are on screen in ${view}`);
      for (const block of blocks) {
        await driver.mouse("mouseMoved", block.x, block.y, { button: "none" });
        const found = await driver.waitFor(`(() => {
          const pane = document.querySelector(".lx-md-editor").closest(".markdown-preview-content")?.getBoundingClientRect() ?? document.querySelector(".lx-md-editor").getBoundingClientRect();
          const rail = document.querySelector(".lx-md-editor .visual-heading-rail-nav")?.getBoundingClientRect();
          const buttons = [...document.querySelectorAll(".lx-md-block-controls button")];
          if (!buttons.length) return null;
          return buttons.map((button) => {
            const rect = button.getBoundingClientRect();
            const x = rect.left + rect.width / 2;
            const y = rect.top + rect.height / 2;
            return {
              name: button.getAttribute("aria-label"),
              inPane: rect.left >= pane.left && rect.right <= pane.right,
              onRail: Boolean(rail && rect.left < rail.right && rail.left < rect.right && rect.top < rail.bottom && rail.top < rect.bottom),
              hits: button.contains(document.elementFromPoint(x, y)),
            };
          });
        })()`, { timeout: 5_000, what: `block controls for the block at ${block.y}px in ${view}` });
        for (const control of found) {
          if (!control.inPane) throw new Error(`${view}: ${control.name} lies outside the editor's pane`);
          if (control.onRail) throw new Error(`${view}: ${control.name} is drawn over the heading rail`);
          if (!control.hits) throw new Error(`${view}: a press on ${control.name} lands on something else`);
        }
        if (view === "Split" && !found.some((control) => control.name === "Add block below")) throw new Error("Split: a block's controls have no Add block below");
      }
    }
  },
};

const HTML_CARD_CASES = [
  // The paragraph beside the card that a press goes to, and which end of it.
  { text: "Alpha paragraph above.\n\n<!-- note\n\nbelow", paragraph: "Alpha", edge: "end" },
  { text: "Alpha paragraph above.\n\n<div>\n<p>Hello from HTML</p>\n</div>\n\nOmega after.", paragraph: "Omega", edge: "start" },
];

// Where WebKit mistook the caret for already there, about six presses in ten stayed in the card.
const HTML_CARD_TRIES = 6;

export const MARKDOWN_HTML_CARD_EXIT = {
  name: "markdown-html-card-exit",
  description: "A raw HTML card entered by its drawing, then the end of the paragraph above it or the start of the one below pressed: what is typed next goes into that paragraph.",
  query: {},
  width: 1280,
  height: 800,
  async run(driver) {
    await driver.openFile("notes/note-000.md");
    await driver.selectView("Split");
    // The source editor's view, found as EditorView.findFromDOM does.
    const source = `document.querySelector(".cm-editor .cm-content").cmTile.root.view`;
    const card = `.lx-md-surface .lx-md-raw[data-kind="html"]`;
    for (const { text, paragraph, edge } of HTML_CARD_CASES) {
      for (let attempt = 1; attempt <= HTML_CARD_TRIES; attempt += 1) {
        const what = `attempt ${attempt}, the ${edge} of "${paragraph}…"`;
        // From the source pane each time, so the card is entered as it is by someone coming to the preview.
        await driver.evaluate(`${source}.focus()`);
        await driver.evaluate(`${source}.dispatch({ changes: { from: 0, to: ${source}.state.doc.length, insert: ${JSON.stringify(text)} } })`);
        // The preview catches up with the source late, and the last attempt's "Q" shows until it has.
        const target = `[...document.querySelectorAll(".lx-md-surface > p")].find((p) => p.textContent.startsWith(${JSON.stringify(paragraph)}))`;
        await driver.waitFor(`!document.querySelector(".lx-md-surface").textContent.includes("Q") && ${target} && document.querySelector(${JSON.stringify(`${card}[data-preview="true"]`)})`, { what: `the drawn card, ${what}` });
        await driver.click(`${card} .lx-md-html-preview`);
        await driver.waitFor(`document.querySelector(${JSON.stringify(`${card}[data-preview="false"]`)})`, { what: `the card's source, ${what}` });
        // A person reads the source before leaving it; pressing at once does not always find the caret misplaced.
        await driver.evaluate("new Promise((done) => setTimeout(done, 300))");
        const at = await driver.evaluate(`(() => {
          const box = ${target}.getBoundingClientRect();
          return { x: ${edge === "end" ? "box.right - 6" : "box.left + 1"}, y: box.top + box.height / 2 };
        })()`);
        await driver.clickAt(at.x, at.y);
        // The card draws again once the caret has left it; a caret held in it keeps the source on screen.
        await driver.waitFor(`document.querySelector(${JSON.stringify(`${card}[data-preview="true"]`)})`, { timeout: 5_000, what: `the caret to leave the card, ${what}` });
        await driver.type("Q");
        const typed = await driver.waitFor(`(() => {
          const value = ${source}.state.doc.toString();
          return value.includes("Q") && value;
        })()`, { timeout: 5_000, what: `the typed letter, ${what}` });
        const line = typed.split("\n").find((each) => each.includes("Q"));
        if (!line.includes(paragraph)) throw new Error(`${what}: the letter went into ${JSON.stringify(line)}`);
      }
    }
  },
};
