// The Lattice typography and interaction styles the embedded editor runs with,
// and the Tailwind sources that make the utilities used by Lattice's patches
// exist at all. Split out of server.mjs, which stages the runtime.

import { readdirSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { moduleFilePath, requireContract } from "./patch-contract.mjs";

const RUNTIME_ROOT = fileURLToPath(new URL(".", import.meta.url));

const LATTICE_EDITOR_STYLES = `

/* Open Slide uses brand for editor interactions: the Present button, active
   page number, selected thumbnail, resize affordance, and focus indicators.
   Lattice's subtle active surface gives those controls a light-gray treatment;
   destructive/status colors remain semantically distinct. */
:root {
  --brand: var(--accent);
  --brand-foreground: var(--accent-foreground);
  --brand-soft: var(--accent);
  --ring: var(--muted-foreground);
  --sidebar-ring: var(--muted-foreground);
}

/* Speaker notes nest lists three deep, and upstream marks the third level with
   a square. Lattice's list markers are always round. */
.md :is(ul, ol) :is(ul, ol) ul {
  list-style-type: disc;
}

/* Keep small labels such as the active page number legible while backgrounds
   and selection outlines use the lighter active surface above. */
.text-brand {
  color: var(--muted-foreground);
}

/* The split Present control is a flat Lattice surface. Open Slide's brand
   button adds a bottom shadow that reads as a stray border, and brightens an
   already-light neutral on hover. Preserve only the divider between halves. */
[data-lattice-present] > button {
  box-shadow: none;
  filter: none;
}
[data-lattice-present] > button + button {
  box-shadow: inset 1px 0 0 oklch(0 0 0 / 0.12);
}
[data-lattice-present] > button:hover {
  background: color-mix(in oklch, var(--brand) 94%, black);
  filter: none;
}
[data-lattice-present] > button:active {
  background: color-mix(in oklch, var(--brand) 90%, black);
  filter: none;
}

/* Comment mode outlines its targets in brand, which the light active surface
   above leaves nearly invisible on a white page. Draw those outlines in the
   edit overlay's blue instead; the pins and buttons keep Lattice's surface. */
[data-comment-layer] .border-brand {
  border-color: var(--color-blue-500);
}
[data-comment-layer] .border-brand\\/70 {
  border-color: color-mix(in oklch, var(--color-blue-500) 70%, transparent);
}
[data-comment-layer] .border-brand\\/50 {
  border-color: color-mix(in oklch, var(--color-blue-500) 50%, transparent);
}
[data-comment-layer] .bg-brand\\/10 {
  background-color: color-mix(in oklch, var(--color-blue-500) 10%, transparent);
}
[data-comment-layer] .bg-brand\\/5 {
  background-color: color-mix(in oklch, var(--color-blue-500) 5%, transparent);
}

/* The save action sits inside an already elevated card. Its brand variant's
   extra bottom shadow reads as a dark border rather than useful depth. */
[data-lattice-save-card] [data-variant="brand"] {
  box-shadow: none;
  filter: none;
}

/* Lattice never shows pure white or a black control. Upstream's light theme
   paints cards, popovers (and the export toast, which uses the popover token)
   in pure white. The :not(.dark) guard matters: this rule comes after
   upstream's .dark block at equal specificity and would otherwise override
   the dark theme. */
:root:not(.dark) {
  --card: #fafafa;
  --popover: #fafafa;
  /* Menus, dialogs and the save card are translucent blurred panels; upstream
     fills them with pure white, so the light panel is #FAFAFA at its opacity. */
  --material: rgb(250 250 250 / 0.72);
}

/* Upstream's dark theme is near-black (toolbar #030303, canvas #101010) beside
   Lattice's #1F1F22 panels, so the editor takes the panel surface and every
   step above it is lifted to stay visible on it. :root keeps the presenter,
   which is dark through a nested .dark, on upstream's stage black. */
:root.dark {
  --background: #1f1f22;
  --canvas: #1f1f22;
  --sidebar: #1f1f22;
  --card: #252528;
  --popover: #252528;
  --material: rgb(37 37 40 / 0.72);
  --secondary: #2a2a2e;
  --muted: #29292d;
  --accent: #303034;
}

/* The selection's resize and rotate handles are filled with the page
   background, which would make them dark blocks. They sit on the slide, so
   they stay as in the light theme. */
:root.dark .border-blue-500.bg-background {
  background-color: #fafafa;
}

/* The control role: the solid fill of a primary action or a selected control.
   Upstream paints it with --foreground, the same token that draws text, which
   is near-black in the light theme. transformOpenSlideControlRoles renames
   those fills to bg-control, so the role gets its own token and --foreground
   keeps drawing text. In the dark theme the role is upstream's own fill. */
:root {
  --lattice-control: var(--foreground);
  --lattice-control-hover: color-mix(in oklch, var(--foreground) 90%, transparent);
}
:root:not(.dark) {
  --lattice-control: oklch(0.5 0 0);
  --lattice-control-hover: oklch(0.45 0 0);
}
@theme inline {
  --color-control: var(--lattice-control);
  --color-control-hover: var(--lattice-control-hover);
}

/* A slide's text being edited is selected as the PDF is: slide-selection.mjs
   draws the shape, and the webview's square highlight is clear over text that
   keeps its own colour. */
[data-slide-editing]::selection,
[data-slide-editing] ::selection {
  background: transparent;
  color: currentcolor;
}
svg[data-lattice-selection] {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  overflow: visible;
  pointer-events: none;
}
svg[data-lattice-selection] path {
  fill: rgb(61 122 242 / 0.35);
}

/* Match Lattice's quiet, hover-revealed PDF and editor scrollbar. */
@media (pointer: fine) {
  [data-slot="scroll-area"]:has([data-slot="scroll-area-viewport"] aside)
    > [data-slot="scroll-area-scrollbar"] {
    padding: 0;
    border: 0;
    opacity: 0;
    transition: opacity 120ms ease-out 160ms;
  }
  [data-slot="scroll-area"]:has([data-slot="scroll-area-viewport"] aside)
    > [data-slot="scroll-area-scrollbar"][data-hovering],
  [data-slot="scroll-area"]:has([data-slot="scroll-area-viewport"] aside)
    > [data-slot="scroll-area-scrollbar"][data-scrolling] {
    opacity: 1;
    transition-duration: 160ms;
    transition-delay: 0ms;
  }
  [data-slot="scroll-area"]:has([data-slot="scroll-area-viewport"] aside)
    > [data-slot="scroll-area-scrollbar"] > [data-slot="scroll-area-thumb"] {
    flex: none;
    width: 4px;
    margin: 8px auto;
    transform: translateX(-2px);
    background: color-mix(in srgb, var(--foreground) 8%, transparent);
    transition: background-color 160ms ease-in-out, width 160ms ease-in-out;
  }
  [data-slot="scroll-area"]:has([data-slot="scroll-area-viewport"] aside)
    > [data-slot="scroll-area-scrollbar"]:hover > [data-slot="scroll-area-thumb"] {
    width: 6px;
    background: color-mix(in srgb, var(--foreground) 12%, transparent);
  }
  [data-slot="scroll-area"]:has([data-slot="scroll-area-viewport"] aside)
    > [data-slot="scroll-area-scrollbar"] > [data-slot="scroll-area-thumb"]:active {
    background: color-mix(in srgb, var(--foreground) 16%, transparent);
  }
}
`;

/**
 * Tailwind scans files on disk, not the transformed TSX, so every runtime
 * module carrying Lattice-only utilities has to be named as a source. Naming
 * the folder's modules keeps a new patch from silently losing its styling:
 * a class Tailwind never emits is a control with no surface at all.
 */
function patchSources() {
  return readdirSync(RUNTIME_ROOT)
    .filter((file) => file.endsWith(".mjs"))
    .sort()
    .map((file) => `@source ${JSON.stringify(path.join(RUNTIME_ROOT, file).replaceAll("\\", "/"))};`)
    .join("\n");
}

/**
 * Utilities the control-role rename writes into upstream source. Tailwind
 * scans this module on disk (see patchSources) and never sees the transformed
 * TSX, so each one has to appear here as a literal for its rule to exist.
 */
export const CONTROL_ROLE_UTILITIES = [
  "bg-control",
  "hover:bg-control-hover",
  "aria-expanded:bg-control-hover",
  "data-pressed:bg-control",
  "border-control",
  "data-pressed:border-control",
];

// A class token starts after whitespace or a quote, so tints with a variant
// the control role does not own (dark:focus:bg-foreground/10) never match.
const CLASS_START = "(?<=[\"'`\\s])";
const CONTROL_FILL = new RegExp(`${CLASS_START}((?:data-pressed:)?)bg-foreground(?![\\w/\\[-])`, "g");
const CONTROL_FILL_HOVER = new RegExp(`${CLASS_START}((?:hover|aria-expanded):)bg-foreground/(?:85|90)(?![\\w/\\[-])`, "g");
const CONTROL_BORDER = new RegExp(`${CLASS_START}((?:data-pressed:)?)border-foreground(?![\\w/\\[-])`, "g");

/**
 * Give upstream's solid control fills (primary buttons, pressed toggles, the
 * upload label, the active logo variant, slider range and thumb outline) the
 * control role instead of --foreground. Tooltips stay on --foreground: they
 * are a dark bubble, not a control.
 */
function transformOpenSlideControlRoles(source, id) {
  const modulePath = moduleFilePath(id);
  if (!modulePath.includes("/@open-slide/core/src/app/") || !/\.tsx$/.test(modulePath)) return null;
  if (modulePath.endsWith("/components/ui/tooltip.tsx")) return null;
  const next = source
    .replace(CONTROL_FILL_HOVER, "$1bg-control-hover")
    .replace(CONTROL_FILL, "$1bg-control")
    .replace(CONTROL_BORDER, "$1border-control");
  return next === source ? null : next;
}

export function transformOpenSlideEditorStyles(source, id) {
  const modulePath = moduleFilePath(id);
  if (!modulePath.endsWith("/@open-slide/core/src/app/styles.css")) return transformOpenSlideControlRoles(source, id);
  const fontImport = '@import "@fontsource-variable/geist";';
  requireContract(source, [fontImport, '"Geist Variable"'], "editor font");
  const withLatticeFont = source
    .replace(fontImport, '@import "@fontsource-variable/inter";')
    .replaceAll('"Geist Variable"', '"Inter Variable"');
  return `${withLatticeFont}\n${patchSources()}\n${LATTICE_EDITOR_STYLES}`;
}
