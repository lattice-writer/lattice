import type { CSSProperties, ReactNode } from "react";
import { SPLIT_MINIMUMS, splitGridTemplate, useSplitLayout } from "./use-split-layout";

/**
 * A document's source and its preview: side by side with the divider between
 * them, or in a narrow panel one over the other, or the source alone.
 */
export function DocumentSplit({ editor, preview, label }: {
  editor: ReactNode;
  preview: ReactNode;
  /** What the divider resizes, for assistive technology. */
  label: string;
}) {
  const { splitRef, layout, splitRatio: ratio, beginSplitResize, nudgeSplit } = useSplitLayout();
  return (
    <div
      ref={splitRef}
      className="split-canvas"
      data-tour="split-workspace"
      data-layout={layout}
      data-minimum-workspace-width={SPLIT_MINIMUMS.source + SPLIT_MINIMUMS.preview + 1}
      style={layout === "side" ? {
        gridTemplateColumns: splitGridTemplate(SPLIT_MINIMUMS),
        "--split-ratio": ratio,
      } as CSSProperties : undefined}
    >
      {editor}
      {layout !== "side" ? <div className="split-rule" /> : <div
        className="split-resizer"
        role="separator"
        aria-label={label}
        aria-orientation="vertical"
        tabIndex={0}
        onPointerDown={beginSplitResize}
        aria-valuemin={20}
        aria-valuemax={80}
        aria-valuenow={Math.round(ratio * 100)}
        onKeyDown={(event) => {
          if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
          event.preventDefault();
          nudgeSplit(event.key === "ArrowLeft" ? -0.03 : 0.03);
        }}
      />}
      {preview}
    </div>
  );
}
