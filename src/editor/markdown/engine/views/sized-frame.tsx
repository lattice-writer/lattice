/**
 * An iframe whose page cannot be measured (another site, or a file that is not
 * a page), drawn at the size its source gives it and scaled as a fitted page is
 * (fit-box.ts). Its height is always the source's, so it always has a bottom bar.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { useLayoutEffect, useRef } from "react";
import type { Editor } from "@tiptap/react";
import { iframeSize, pageWidth, resizeIframe, type NewIframeSize } from "../iframe-source";
import { commitGesture, ResizeHandles, useEdgeResize } from "./edge-resize";
import { drawnHeight, frameBox, narrowest, scaledFrame } from "./fit-box";
import { HtmlSandboxFrame } from "./html-sandbox-frame";
import { PAGE_LINE, usePageLine, type KeptSize } from "./page-line";

/** The narrowest a frame is dragged while the width of its page is not known. */
const MIN_WIDTH = 160;

export function SizedFrame({ source, editor, share = false, onChange }: {
  source: string;
  editor: Editor;
  /** An item of a row, whose width the row's bars set. */
  share?: boolean;
  /** Put `next` in the source; true when it went in. */
  onChange: (next: string) => boolean;
}) {
  const outer = useRef<HTMLDivElement>(null);
  const box = useRef<HTMLDivElement>(null);
  const { width: line, text, held, offer } = usePageLine(outer);
  const size = iframeSize(source);
  const resized = pageWidth(source);
  const fitted = frameBox({
    written: {
      width: held ? (held.width === "100%" ? held.width : `${held.width}px`) : size?.width ?? null,
      height: size?.height ?? null,
      pageWidth: held?.pageWidth ?? resized,
    },
    line,
    auto: text,
    share,
  });
  const commit = (next: NewIframeSize) => commitGesture(editor, () => onChange(resizeIframe(source, next)));
  const { dragged, grab } = useEdgeResize({
    editor,
    box,
    minWidth: fitted.page === null ? MIN_WIDTH : narrowest(fitted.page),
    centered: true,
    onResize: ({ edge, width, height, from, fullLine }) => commit(edge === "bottom"
      ? { height: Math.round(height / fitted.scale) }
      // A box dragged to the whole line keeps to it as the window changes, as `100%` says.
      : { width: fullLine ? "100%" : width, pageWidth: fitted.page ?? Math.round(from) }),
  });
  const bySide = dragged && dragged.edge !== "bottom" ? dragged : null;
  const page = fitted.page ?? (bySide && Math.round(bySide.from));
  const scale = bySide && page ? bySide.width / page : fitted.scale;
  const height = dragged && !bySide ? dragged.height / scale : size?.height;

  const kept: KeptSize | null = !line || resized || fitted.page === null || fitted.width === null ? null
    : share ? { width: "100%", pageWidth: Math.round(line / fitted.scale) }
    : { width: fitted.width >= line - 1 ? "100%" : fitted.width, pageWidth: fitted.page };
  useLayoutEffect(() => offer(kept));

  return (
    <div ref={outer} className={PAGE_LINE} contentEditable={false}>
      <div
        ref={box}
        className="lx-md-iframe"
        data-resizing={dragged ? "" : undefined}
        style={{ width: bySide?.width ?? fitted.width ?? (share ? undefined : size?.width) }}
      >
        <HtmlSandboxFrame
          source={source}
          size={{ height, aspectRatio: size?.aspectRatio, ...scaledFrame(page, scale) }}
          room={scale === 1 || !page ? undefined : drawnHeight(height, size?.aspectRatio, page, scale)}
        />
        {editor.isEditable && (
          <ResizeHandles
            onGrab={grab}
            bottom
            sides={!share}
            onReset={() => {
              if (resized) commit({ width: resized, pageWidth: null });
            }}
          />
        )}
      </div>
    </div>
  );
}
