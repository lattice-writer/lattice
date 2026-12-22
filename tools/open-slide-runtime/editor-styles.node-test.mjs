import assert from "node:assert/strict";
import test from "node:test";
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, readdirSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { CONTROL_ROLE_UTILITIES, transformOpenSlideEditorStyles } from "./editor-styles.mjs";

const STYLES_ID = "/runtime/node_modules/@open-slide/core/src/app/styles.css?direct";
const source = `@import "@fontsource-variable/geist";
@theme inline { --font-sans: "Geist Variable", sans-serif; }`;

// Standing look rule: no pure white anywhere, and buttons, sliders and toggles
// are never black. Upstream's light theme breaks both.
test("the light editor theme has no pure white surface and its control role is not black", () => {
  const transformed = transformOpenSlideEditorStyles(source, STYLES_ID);
  const lightTokens = transformed.match(/:root:not\(\.dark\) \{([^}]*)\}/)?.[1] ?? "";
  assert.match(lightTokens, /--card: #fafafa/);
  assert.match(lightTokens, /--popover: #fafafa/);
  const roleRules = [...transformed.matchAll(/:root:not\(\.dark\) \{([^}]*--lattice-control:[^}]*)\}/g)];
  const fill = roleRules[0]?.[1].match(/--lattice-control: oklch\(([\d.]+) 0 0\)/);
  assert.ok(fill && Number(fill[1]) > 0.3, "control fill must not be black");
  assert.match(transformed, /@theme inline \{[^}]*--color-control: var\(--lattice-control\)/);
  assert.match(transformed, /:root \{[^}]*--lattice-control: var\(--foreground\)/, "dark theme keeps upstream's fill");
  assert.doesNotMatch(transformed, /oklch\(1 0 0\)(?!\s*\/)/);
});

test("every utility the rename writes is spelled out where Tailwind scans for it", () => {
  const scanned = readFileSync(new URL("./editor-styles.mjs", import.meta.url), "utf8");
  for (const utility of CONTROL_ROLE_UTILITIES) assert.ok(scanned.includes(`"${utility}"`), utility);
});

const PACKAGE_ID = (file) => `/runtime/node_modules/@open-slide/core/src/app/${file}?direct`;

test("the control role leaves tints, tooltips and other themes' variants on --foreground", () => {
  const tints = `"focus:bg-foreground/[0.07] dark:focus:bg-foreground/10 hover:border-foreground/20 focus-visible:border-foreground/40"`;
  assert.equal(transformOpenSlideEditorStyles(tints, PACKAGE_ID("components/ui/select.tsx")), null);
  const tooltip = `"rounded-md bg-foreground px-3 text-background"`;
  assert.equal(transformOpenSlideEditorStyles(tooltip, PACKAGE_ID("components/ui/tooltip.tsx")), null);
  const fills = `"bg-foreground text-background hover:bg-foreground/90 aria-expanded:bg-foreground/85 data-pressed:bg-foreground data-pressed:border-foreground border border-foreground"`;
  assert.equal(
    transformOpenSlideEditorStyles(fills, PACKAGE_ID("components/ui/button.tsx")),
    `"bg-control text-background hover:bg-control-hover aria-expanded:bg-control-hover data-pressed:bg-control data-pressed:border-control border border-control"`,
  );
});

// Reads the pinned upstream package, so an upgrade that adds a control fill the
// rename does not reach fails here instead of shipping a black control.
function pinnedUpstreamSources() {
  const root = fileURLToPath(new URL(".", import.meta.url));
  const spec = JSON.parse(readFileSync(path.join(root, "package.json"), "utf8")).dependencies["@open-slide/core"];
  const archive = path.join(root, spec.replace(/^file:/, ""));
  const dir = mkdtempSync(path.join(tmpdir(), "lattice-open-slide-upstream-"));
  try {
    execFileSync("tar", ["-xzf", archive, "-C", dir, "package/src/app"]);
    const files = new Map();
    const walk = (folder) => {
      for (const entry of readdirSync(folder, { withFileTypes: true })) {
        const full = path.join(folder, entry.name);
        if (entry.isDirectory()) walk(full);
        else if (full.endsWith(".tsx")) files.set(path.relative(path.join(dir, "package/src/app"), full).replaceAll("\\", "/"), readFileSync(full, "utf8"));
      }
    };
    walk(path.join(dir, "package/src/app"));
    return files;
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

// Source: LATT-794 proposal B. The toggle group's pressed item, the Upload
// label and the active logo variant each painted --foreground by a different
// element, so each needed its own selector.
test("the pinned editor's toggle group, upload label and logo toggle take the control role", () => {
  const files = pinnedUpstreamSources();
  const out = (file) => transformOpenSlideEditorStyles(files.get(file), PACKAGE_ID(file)) ?? files.get(file);
  assert.match(out("components/ui/toggle.tsx"), /data-pressed:bg-control /);
  assert.match(out("components/ui/toggle.tsx"), /data-pressed:border-control/);
  const assets = out("components/asset-view.tsx");
  assert.match(assets, /rounded-\[5px\] bg-control px-3[^']*text-background/, "upload label");
  assert.match(assets, /hover:bg-control-hover/, "upload label hover");
  assert.equal([...assets.matchAll(/\? 'bg-control text-background'/g)].length, 2, "active logo variants");
  assert.match(out("components/ui/button.tsx"), /'bg-control text-background'/);
  assert.match(out("components/ui/slider.tsx"), /absolute bg-control /);
});

test("no solid --foreground fill is left in the pinned editor except the tooltip's", () => {
  const files = pinnedUpstreamSources();
  const solid = /(?<=["'`\s])(?:(?:hover|aria-expanded|data-pressed):)?(?:bg|border)-foreground(?:\/(?:85|90))?(?![\w/\[-])/g;
  const left = [];
  for (const [file, text] of files) {
    const out = transformOpenSlideEditorStyles(text, PACKAGE_ID(file)) ?? text;
    for (const match of out.matchAll(solid)) left.push(`${file}: ${match[0]}`);
  }
  assert.deepEqual(left, ["components/ui/tooltip.tsx: bg-foreground"]);
});
