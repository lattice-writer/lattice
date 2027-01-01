import type { CSSProperties, PointerEvent, ReactNode, Ref } from "react";
import { SPLIT_MINIMUMS, splitGridTemplate } from "./use-split-layout";

/** A document's source beside its preview, with the divider between them. */
export function DocumentSplit({ splitRef, ratio, editor, preview, label, onResizeStart, onNudge }: {
  splitRef: Ref<HTMLDivElement>;
  /** The source's share of the width. */
  ratio: number;
  editor: ReactNode;
  preview: ReactNode;
  /** What the divider resizes, for assistive technology. */
  label: string;
  onResizeStart: (event: PointerEvent<HTMLDivElement>) => void;
  onNudge: (delta: number) => void;
}) {
  return (
    <div
      ref={splitRef}
      className="split-canvas"
      data-tour="split-workspace"
      data-minimum-workspace-width={SPLIT_MINIMUMS.source + SPLIT_MINIMUMS.preview + 1}
      style={{
        gridTemplateColumns: splitGridTemplate(SPLIT_MINIMUMS),
        "--split-ratio": ratio,
      } as CSSProperties}
    >
      {editor}
      <div
        className="split-resizer"
        role="separator"
        aria-label={label}
        aria-orientation="vertical"
        tabIndex={0}
        onPointerDown={onResizeStart}
        aria-valuemin={20}
        aria-valuemax={80}
        aria-valuenow={Math.round(ratio * 100)}
        onKeyDown={(event) => {
          if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
          event.preventDefault();
          onNudge(event.key === "ArrowLeft" ? -0.03 : 0.03);
        }}
      />
      {preview}
    </div>
  );
}
