// Puts the selection shape on the slide editor's text editing: an import and a
// call in upstream's inline editor, and the modules that import resolves to.

import { existsSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { moduleFilePath, replaceRequired } from "./patch-contract.mjs";

const RUNTIME_ROOT = fileURLToPath(new URL(".", import.meta.url));

// The app's own geometry: the staged runtime carries a copy
// (scripts/prepare-presentation-runtime.mjs); a checkout reads the source.
const STAGED_SHAPE = path.join(RUNTIME_ROOT, "selection-shape");
const SELECTION_SHAPE_DIR = existsSync(STAGED_SHAPE) ? STAGED_SHAPE : path.resolve(RUNTIME_ROOT, "../../src/lib/selection-shape");

const MODULE = "virtual:lattice-slide-selection";
const PAGE_SCRIPT = path.join(RUNTIME_ROOT, "slide-selection.mjs");

/** What the page imports from outside the runtime's node_modules, which the server must be allowed to serve. */
export const SELECTION_SERVED = [PAGE_SCRIPT, SELECTION_SHAPE_DIR];

export function resolveSelectionModule(id) {
  if (id === MODULE) return PAGE_SCRIPT;
  const shape = id.match(/^virtual:lattice-selection-shape\/(measure|shape)$/);
  return shape ? path.join(SELECTION_SHAPE_DIR, `${shape[1]}.ts`) : undefined;
}

export function transformOpenSlideTextSelection(source, id) {
  if (!moduleFilePath(id).endsWith("/@open-slide/core/src/app/components/inspector/inline-text-editor.tsx")) return null;
  const contract = "inline text editor";
  let next = replaceRequired(
    source,
    "    document.head.appendChild(styleEl);\n",
    "    document.head.appendChild(styleEl);\n    const stopLatticeSelection = drawSlideSelection(anchor, layerRef.current);\n",
    contract,
  );
  next = replaceRequired(next, "      styleEl.remove();\n", "      styleEl.remove();\n      stopLatticeSelection();\n", contract);
  return `import { drawSlideSelection } from "${MODULE}";\n${next}`;
}
