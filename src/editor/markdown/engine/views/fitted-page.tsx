/**
 * A project page an HTML block embeds, in a box fitted to the page: no wider
 * than the width the source writes, the page's content or the line, and as tall
 * as the content. The source's sizes are only limits, so a note written before
 * the page was measured fits too, and opening it writes nothing. A side bar
 * changes the width, the page wraps to it, and the height follows.
 *
 * A page with no height of its own (as tall as its window), or taller than
 * MAX_HEIGHT, is drawn at the written height and keeps the bottom bar.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { useEffect, useLayoutEffect, useReducer, useRef, type ReactNode, type PointerEvent as ReactPointerEvent } from "react";
import { useLingui } from "@lingui/react/macro";
import type { Editor } from "@tiptap/react";
import { AlignCenter, AlignLeft, AlignRight, Code } from "lucide-react";
import { htmlSourceFromDataUrl, pageDataUrl } from "../../../../canvas/html-sandbox-document";
import { IconButton } from "../../../../components/ui/icon-button";
import { useProjectAssetHost } from "../../project-image-host";
import { flushPendingEdit } from "../host-history";
import { alignIframe, iframeAlign, iframeSize, resizeIframe, writtenSize, type IframeAlign } from "../iframe-source";
import { ResizeHandles, takeFocus, useEdgeResize } from "./edge-resize";
import { fitBox, MIN_PAGE_WIDTH, PAGE_MAX_HEIGHT } from "./fit-box";
import { HtmlSandboxFrame, type FrameFit } from "./html-sandbox-frame";

/** `html` is null for a file that could not be read. */
type Loaded = { html: string | null } | null;

const replaceLoaded = (_: Loaded, next: Loaded) => next;
const replaceNumber = (_: number, next: number) => next;
const replaceFit = (_: FrameFit | null, next: FrameFit) => next;

// Decoded here: the classic app's policy lets no script fetch a data URL.
const pageText = async (url: string) => htmlSourceFromDataUrl(await pageDataUrl(url));

export function FittedPage({ source, path, editor, share = false, onChange, onEditSource, onDragLabel, fallback }: {
  source: string;
  /** The page's path in the project. */
  path: string;
  editor: Editor;
  /** An item of a row, whose width the row's bars set and whose buttons the row draws. */
  share?: boolean;
  /** Put `next` in the source; true when it went in. */
  onChange: (next: string) => boolean;
  onEditSource?: () => void;
  onDragLabel?: (event: ReactPointerEvent<HTMLElement>) => void;
  /** Drawn instead where the page cannot be read, so it says so as any other frame does. */
  fallback: ReactNode;
}) {
  const { t } = useLingui();
  const { loadAsset, revision } = useProjectAssetHost();
  const [loaded, setLoaded] = useReducer(replaceLoaded, null);
  const [fit, setFit] = useReducer(replaceFit, null);
  const [line, setLine] = useReducer(replaceNumber, 0);
  const outer = useRef<HTMLDivElement>(null);
  const box = useRef<HTMLDivElement>(null);
  const editable = editor.isEditable;
  const align = iframeAlign(source);

  useEffect(() => {
    let cancelled = false;
    void loadAsset!(path)
      .then((url) => (url ? pageText(url) : null))
      .catch(() => null)
      .then((html) => {
        if (!cancelled) setLoaded({ html });
      });
    return () => { cancelled = true; };
  }, [loadAsset, path, revision]);

  const unreadable = loaded?.html === null;
  useLayoutEffect(() => {
    const element = outer.current;
    if (!element) return;
    setLine(element.clientWidth);
    const observer = new ResizeObserver(() => setLine(element.clientWidth));
    observer.observe(element);
    return () => observer.disconnect();
  }, [unreadable]);

  /** A finished gesture is published on its own, so one undo takes back just it. */
  const commit = (next: string) => {
    if (next === source) return;
    flushPendingEdit(editor);
    if (!onChange(next)) return;
    flushPendingEdit(editor);
    takeFocus(editor);
  };

  const size = iframeSize(source);
  const written = {
    width: writtenSize(source, "width"),
    height: writtenSize(source, "height"),
    aspectRatio: size?.aspectRatio,
  };
  const { natural, free, ...fitted } = fitBox({ written, fit, line, share });
  const { dragged, grab } = useEdgeResize({
    editor,
    box,
    minWidth: Math.min(MIN_PAGE_WIDTH, natural || MIN_PAGE_WIDTH),
    maxWidth: natural || undefined,
    centered: align === "center",
    reflows: true,
    onResize: ({ edge, width, height, fullLine }) => {
      if (edge === "bottom") commit(resizeIframe(source, { height }));
      // Dragged as wide as the content goes, the page is left to fit itself again. The height written beside the width
      // is for readers of the file that do not measure the page.
      else commit(resizeIframe(source, { width: fullLine ? "100%" : width, height: free || !fit ? undefined : fit.height }));
    },
  });
  const width = dragged && dragged.edge !== "bottom" ? dragged.width : fitted.width;
  const height = dragged?.edge === "bottom" ? dragged.height : fitted.height;

  if (unreadable) return fallback;
  return (
    <div ref={outer} className="lx-md-fit" contentEditable={false}>
      <div
        ref={box}
        className="lx-md-iframe lx-md-fit-box"
        data-align={share ? undefined : align}
        data-resizing={dragged ? "" : undefined}
        data-more={(fit && fit.height > PAGE_MAX_HEIGHT && fit.more) || undefined}
        style={{ width: width || undefined }}
      >
        {/* Export PDF waits for the page's text as for its drawing (print-drawn.ts). */}
        {loaded?.html != null
          ? (
            <HtmlSandboxFrame
              source={loaded.html}
              path={path}
              fit={{
                height,
                // Measured at a narrower line and filling it: ask again once the frame is as wide as the line.
                line: fitted.stale && line && width >= line - 1 ? line : null,
                onFit: setFit,
              }}
            />
          )
          : <div className="lx-md-html-frame" data-loading style={{ height }} />}
        {editable && (
          <ResizeHandles
            onGrab={grab}
            bottom={free}
            sides={!share}
            onReset={() => {
              if (written.width !== null && written.width !== "100%") commit(resizeIframe(source, { width: "100%" }));
            }}
          />
        )}
        {!share && (
          // The press stays off the block, which would open its source for it.
          <span
            className="lx-md-image-toolbar lx-md-fit-tools"
            onMouseDown={(event) => {
              event.preventDefault();
              event.stopPropagation();
            }}
          >
            {editable && line - width > 8 && (
              <span className="lx-md-image-toolbar-group" role="group" aria-label={t`Alignment`}>
                {([
                  ["left", AlignLeft, t`Align left`],
                  ["center", AlignCenter, t`Align center`],
                  ["right", AlignRight, t`Align right`],
                ] satisfies [IframeAlign, typeof AlignLeft, string][]).map(([value, Icon, label]) => (
                  <IconButton key={value} size="compact" tooltip={false} label={label} aria-pressed={align === value} onClick={() => commit(alignIframe(source, value))}>
                    <Icon aria-hidden="true" />
                  </IconButton>
                ))}
              </span>
            )}
            {editable && <span className="lx-md-row-tag" data-drag="" onPointerDown={onDragLabel}>{t`HTML`}</span>}
            <IconButton size="compact" tooltip={false} label={t`Edit HTML`} onClick={onEditSource}>
              <Code aria-hidden="true" />
            </IconButton>
          </span>
        )}
      </div>
    </div>
  );
}
