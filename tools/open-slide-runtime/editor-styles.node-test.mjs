import assert from "node:assert/strict";
import test from "node:test";
import { transformOpenSlideEditorStyles } from "./editor-styles.mjs";

const STYLES_ID = "/runtime/node_modules/@open-slide/core/src/app/styles.css?direct";
const source = `@import "@fontsource-variable/geist";
@theme inline { --font-sans: "Geist Variable", sans-serif; }`;

// Standing look rule: no pure white anywhere, and buttons, sliders and toggles
// are never black. Upstream's light theme breaks both.
test("the light editor theme has no pure white surface and no black control fill", () => {
  const transformed = transformOpenSlideEditorStyles(source, STYLES_ID);
  const lightTokens = transformed.match(/:root:not\(\.dark\) \{([^}]*)\}/)?.[1] ?? "";
  assert.match(lightTokens, /--card: #fafafa/);
  assert.match(lightTokens, /--popover: #fafafa/);
  const fill = lightTokens.match(/--lattice-control: oklch\(([\d.]+) 0 0\)/);
  assert.ok(fill && Number(fill[1]) > 0.3, "control fill must not be black");
  for (const selector of [
    ':root:not(.dark) [data-slot="button"].bg-foreground',
    ':root:not(.dark) [data-slot="toggle"][data-pressed]',
    ':root:not(.dark) [data-slot="toggle-group-item"][data-pressed]',
    ':root:not(.dark) label.bg-foreground',
    ':root:not(.dark) button:not([data-slot]).bg-foreground',
    ':root:not(.dark) label.bg-foreground:hover',
    ':root:not(.dark) [data-slot="slider-range"]',
  ]) {
    assert.ok(transformed.includes(selector), `${selector} needs a non-black fill`);
  }
  assert.doesNotMatch(transformed, /oklch\(1 0 0\)(?!\s*\/)/);
});

test("every control override is scoped to the light theme", () => {
  const transformed = transformOpenSlideEditorStyles(source, STYLES_ID);
  const rules = transformed.match(/[^{}]*var\(--lattice-control[^;]*;/g) ?? [];
  assert.ok(rules.length > 0);
  for (const selector of transformed.matchAll(/([^{}]+)\{[^{}]*var\(--lattice-control/g)) {
    for (const part of selector[1].split(",")) assert.match(part.trim(), /^:root:not\(\.dark\)/);
  }
});
