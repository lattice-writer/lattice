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
   in pure white and fills default buttons, slider ranges and pressed toggles
   with --foreground, which is near-black. The :not(.dark) guard matters: this
   rule comes after upstream's .dark block at equal specificity and would
   otherwise override the dark theme. */
:root:not(.dark) {
  --card: #fafafa;
  --popover: #fafafa;
  /* Menus, dialogs and the save card are translucent blurred panels; upstream
     fills them with pure white, so the light panel is #FAFAFA at its opacity. */
  --material: rgb(250 250 250 / 0.72);
  --lattice-control: oklch(0.5 0 0);
  --lattice-control-hover: oklch(0.45 0 0);
}
:root:not(.dark) [data-slot="button"].bg-foreground,
:root:not(.dark) [data-slot="button"][data-pressed],
:root:not(.dark) [data-slot="toggle"][data-pressed],
:root:not(.dark) [data-slot="toggle-group-item"][data-pressed],
:root:not(.dark) label.bg-foreground,
:root:not(.dark) button:not([data-slot]).bg-foreground,
:root:not(.dark) [data-slot="slider-range"] {
  background-color: var(--lattice-control);
}
:root:not(.dark) [data-slot="button"].bg-foreground:hover,
:root:not(.dark) label.bg-foreground:hover,
:root:not(.dark) [data-slot="button"].bg-foreground[aria-expanded="true"] {
  background-color: var(--lattice-control-hover);
}
:root:not(.dark) [data-slot="button"][data-pressed] {
  border-color: var(--lattice-control);
}
:root:not(.dark) [data-slot="slider-thumb"] {
  border-color: var(--lattice-control);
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

export function transformOpenSlideEditorStyles(source, id) {
  const modulePath = moduleFilePath(id);
  if (!modulePath.endsWith("/@open-slide/core/src/app/styles.css")) return null;
  const fontImport = '@import "@fontsource-variable/geist";';
  requireContract(source, [fontImport, '"Geist Variable"'], "editor font");
  const withLatticeFont = source
    .replace(fontImport, '@import "@fontsource-variable/inter";')
    .replaceAll('"Geist Variable"', '"Inter Variable"');
  return `${withLatticeFont}\n${patchSources()}\n${LATTICE_EDITOR_STYLES}`;
}
