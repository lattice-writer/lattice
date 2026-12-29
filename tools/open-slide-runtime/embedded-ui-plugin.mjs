// The Vite plugin that applies Lattice's source patches to Open Slide's UI, in order.

import { transformOpenSlideAgentEntryPoints } from "./agent-chat.mjs";
import { transformOpenSlideAgentPresence } from "./agent-presence.mjs";
import { transformOpenSlideAssets } from "./assets-patch.mjs";
import { transformOpenSlideComments } from "./comments-patch.mjs";
import { transformOpenSlideDeckDrawn } from "./deck-drawn-patch.mjs";
import { transformOpenSlideEditorStyles } from "./editor-styles.mjs";
import { transformOpenSlideExportFrames } from "./export-frames-patch.mjs";
import { transformOpenSlideHomeChrome } from "./home-chrome.mjs";
import { transformOpenSlideInspectorDefault, transformOpenSlideInspectorPanel, transformOpenSlideSelection, transformOpenSlideSelectionBox } from "./inspector-patch.mjs";
import { transformOpenSlideConnectionCopy } from "./locale-copy.mjs";
import { transformOpenSlidePresentBar } from "./present-bar-patch.mjs";
import { transformOpenSlidePrintExport } from "./print-export-patch.mjs";
import { transformOpenSlideSaveFeedback } from "./save-feedback-patch.mjs";
import { resolveSelectionModule, SELECTION_SERVED, transformOpenSlideTextSelection } from "./slide-selection-patch.mjs";
import { transformOpenSlideSlidePages } from "./slide-pages-patch.mjs";
import { transformOpenSlideThumbnailRail } from "./thumbnail-rail-patch.mjs";
import { transformOpenSlideToolbar } from "./toolbar-patch.mjs";
import { transformOpenSlideUpdateCheck } from "./update-check-patch.mjs";

export const embeddedUiPlugin = {
  name: "lattice:embedded-ui",
  enforce: "pre",
  resolveId: resolveSelectionModule,
  // Merged onto the server's own allow list.
  config: () => ({ server: { fs: { allow: SELECTION_SERVED } } }),
  transform(source, id) {
    let transformed = source;
    let changed = false;
    for (const transform of [
      transformOpenSlideEditorStyles,
      transformOpenSlideThumbnailRail,
      transformOpenSlideComments,
      transformOpenSlideInspectorPanel,
      transformOpenSlideInspectorDefault,
      transformOpenSlideSaveFeedback,
      transformOpenSlideSelection,
      transformOpenSlideSelectionBox,
      transformOpenSlideToolbar,
      transformOpenSlideSlidePages,
      transformOpenSlideDeckDrawn,
      transformOpenSlidePrintExport,
      transformOpenSlideExportFrames,
      transformOpenSlideAgentEntryPoints,
      transformOpenSlideAgentPresence,
      transformOpenSlideConnectionCopy,
      transformOpenSlideAssets,
      transformOpenSlideHomeChrome,
      transformOpenSlidePresentBar,
      transformOpenSlideUpdateCheck,
      transformOpenSlideTextSelection,
    ]) {
      const next = transform(transformed, id);
      if (next !== null) {
        transformed = next;
        changed = true;
      }
    }
    return changed ? { code: transformed, map: null } : undefined;
  },
};
