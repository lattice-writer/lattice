/**
 * A page that reports its own size, in a box fitted to it (fit-box.ts): as wide
 * as its content, scaled with the note's text, and as tall as it is. The
 * source's sizes are only limits until the page is resized by hand, so a note
 * written before the page was measured fits too, and opening it writes nothing.
 * A side bar scales the whole page, up to the line; the page does not lay
 * itself out again.
 *
 * A page with no height of its own (as tall as its window), or taller than
 * PAGE_MAX_HEIGHT, is drawn at the written height and has a bottom bar.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { useLayoutEffect, useReducer, useRef, type ReactNode } from "react";
import type { Editor } from "@tiptap/react";
import type { IframeAlign, NewIframeSize } from "../iframe-source";
import { ResizeHandles, useEdgeResize } from "./edge-resize";
import { fitBox, narrowest, PAGE_MAX_HEIGHT, scaledFrame, type WrittenSize } from "./fit-box";
import { HtmlSandboxFrame, type FrameFit } from "./html-sandbox-frame";
import { PAGE_LINE, usePageLine, type KeptSize } from "./page-line";

const replaceFit = (_: FrameFit | null, next: FrameFit) => next;

export function PageBox({ html, path, editor, written, align = "center", share = false, whole = false, unsized = false, onResize, tools }: {
  /** Null while the page is being read. */
  html: string | null;
  /** The page's path in the project, when it is a file of its own. */
  path?: string;
  editor: Editor;
  written: WrittenSize;
  align?: IframeAlign;
  /** An item of a row, whose width the row's bars set. */
  share?: boolean;
  /** Markup with nowhere to write a size: the box takes the whole line. */
  whole?: boolean;
  /** Nothing can write a height for the page. */
  unsized?: boolean;
  /** Absent for a page nobody can resize. */
  onResize?: (size: NewIframeSize) => void;
  /** The buttons on the page's corner; `spare` is the room beside the page. */
  tools?: (spare: number) => ReactNode;
}) {
  const [fit, setFit] = useReducer(replaceFit, null);
  const outer = useRef<HTMLDivElement>(null);
  const box = useRef<HTMLDivElement>(null);
  const { width: line, text, held, offer } = usePageLine(outer);
  const size = held ? { ...written, width: held.width === "100%" ? held.width : `${held.width}px`, pageWidth: held.pageWidth } : written;
  const fitted = fitBox({ written: size, fit, line, auto: text, share, whole, unsized });
  const { page, free } = fitted;
  const { dragged, grab } = useEdgeResize({
    editor,
    box,
    minWidth: narrowest(page),
    centered: align === "center",
    onResize: ({ edge, width, height, fullLine }) => onResize!(edge === "bottom"
      ? { height: Math.round(height / fitted.scale) }
      // The height, in the page's own pixels, is for readers of the file that do not measure the page.
      : { width: fullLine ? "100%" : width, pageWidth: page, height: free || !fit ? undefined : fit.height }),
  });
  const bySide = dragged && dragged.edge !== "bottom" ? dragged : null;
  const scale = bySide ? bySide.width / page : fitted.scale;
  const pageHeight = dragged && !bySide ? dragged.height / scale : fitted.pageHeight;
  const width = bySide?.width ?? fitted.width;

  // What a drag of the line this page stands on would write to keep its layout.
  const kept: KeptSize | null = !line || !onResize || written.pageWidth ? null
    : share ? { width: "100%", pageWidth: Math.round(line / fitted.scale) }
    : { width: fitted.width >= line - 1 ? "100%" : fitted.width, pageWidth: page };
  useLayoutEffect(() => offer(kept));

  return (
    <div ref={outer} className={PAGE_LINE} contentEditable={false}>
      <div
        ref={box}
        className="lx-md-iframe lx-md-fit-box"
        data-align={share ? undefined : align}
        data-resizing={dragged ? "" : undefined}
        data-more={(fit && fit.height > PAGE_MAX_HEIGHT && fit.more) || undefined}
        style={{ width: width || undefined, height: scale === 1 ? undefined : Math.ceil(pageHeight * scale) }}
      >
        {html !== null
          ? <HtmlSandboxFrame source={html} path={path} fit={{ style: { height: pageHeight, ...scaledFrame(page, scale) }, line: fitted.ask, onFit: setFit }} />
          // Export PDF waits for the page's text as for its drawing (print-drawn.ts).
          : <div className="lx-md-html-frame" data-loading style={{ height: Math.ceil(pageHeight * scale) }} />}
        {editor.isEditable && onResize && (
          <ResizeHandles
            onGrab={grab}
            bottom={free && !unsized}
            sides={!share}
            onReset={() => {
              if (written.pageWidth || (written.width !== null && written.width !== "100%")) onResize({ width: "100%", pageWidth: null });
            }}
          />
        )}
        {tools?.(line - width)}
      </div>
    </div>
  );
}
