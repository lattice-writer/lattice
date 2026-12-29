/**
 * Pictures and pages side by side (media-row.ts): the bar between two of them
 * sets how they share the line, each carries its own handle to drag it
 * elsewhere (media-drop.ts), and everything is written back into the row's own
 * line.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { Fragment, useReducer, useRef, type CSSProperties, type PointerEvent as ReactPointerEvent, type ReactNode } from "react";
import { useLingui } from "@lingui/react/macro";
import type { NodeViewProps } from "@tiptap/react";
import { Code, GripVertical, ImageOff } from "lucide-react";
import { IconButton } from "../../../../components/ui/icon-button";
import { useProjectAssetHost, useProjectImage } from "../../project-image-host";
import { useNearViewport } from "../../use-near-viewport";
import { beginItemDrag } from "../chrome/item-drag";
import { flushPendingEdit } from "../host-history";
import { drawableSource } from "../html-image";
import { iframeSize, resizeIframe } from "../iframe-source";
import { dragBar, element, fitWidths, GAP_SHARE, levelWidth, parseRow, setAttribute, setItem, setWidths, snapWidth, type MediaRow, type RowItem } from "../media-row";
import { followResize, ResizeHandles, takeFocus, useEdgeResize } from "./edge-resize";
import { fittedPagePath } from "./fit-box";
import { FittedPage } from "./fitted-page";
import { HtmlSandboxFrame } from "./html-sandbox-frame";
import { ImageProperties, ImageZoom, onPictureLoad, reservedBox, unread } from "./image-view";
import { onLiveNode } from "./view-chrome";

type Editor = NodeViewProps["editor"];
type Sizing = { bar: number; widths: number[]; level: "height" | "width" | null };

/** A picture's width over its height as drawn, or null. */
function ratioOf(item: HTMLElement | null | undefined): number | null {
  const image = item?.querySelector("img");
  return image?.naturalWidth && image.naturalHeight ? image.naturalWidth / image.naturalHeight : null;
}

/** `sized` is false only for a picture alone that states no width, which is drawn at its own size. */
export function RowImage({ item, editable, sized = true, onChange }: { item: RowItem; editable: boolean; sized?: boolean; onChange: (source: string) => void }) {
  const { t } = useLingui();
  const tag = element(item.source);
  const authored = tag?.getAttribute("src") ?? "";
  const alt = tag?.getAttribute("alt") ?? "";
  // A row loads what a picture alone does, the network included.
  const safe = drawableSource(authored);
  // An image is read only as it nears the viewport (R-PERF-4, R-PERF-7).
  const { nearViewport, viewportRef } = useNearViewport<HTMLSpanElement>();
  const image = useProjectImage(safe && authored ? authored : undefined, nearViewport);
  const [loaded, markLoaded] = useReducer(() => true, false);
  const missing = !safe || !authored || image.targetExistence === "missing" || unread(authored, image.src);
  const reserved = image.naturalSize ? reservedBox(image.naturalSize, sized) : undefined;
  return (
    <span className="lx-md-image" data-image-size={sized ? "authored" : "auto"}>
      <span ref={viewportRef} className="lx-md-image-frame" onLoadCapture={onPictureLoad}>
        {missing
          ? (
            <span className="lx-md-image-missing" role="img" aria-label={alt || authored}>
              <ImageOff aria-hidden="true" />
              <span>{alt || authored || t`Image`}</span>
            </span>
          )
          : image.src
            ? (
              <ImageZoom>
                <img
                  src={image.src}
                  alt={alt}
                  title={tag?.getAttribute("title") ?? undefined}
                  style={reserved}
                  decoding="async"
                  draggable={false}
                  className={loaded ? "is-loaded" : undefined}
                  onLoad={(event) => {
                    markLoaded();
                    image.rememberSize(event.currentTarget);
                  }}
                />
              </ImageZoom>
            )
            : <span className="lx-md-image-loading" aria-hidden="true" data-loading={nearViewport ? "" : undefined} style={reserved} />}
        {editable && (
          <span className="lx-md-image-toolbar">
            <ImageProperties
              src={authored}
              alt={alt}
              onChange={(attrs) => {
                let source = item.source;
                if (attrs.src !== undefined) source = setAttribute(source, "src", attrs.src);
                if (attrs.alt !== undefined) source = setAttribute(source, "alt", attrs.alt ?? "");
                onChange(source);
              }}
              onClose={() => {}}
            />
          </span>
        )}
      </span>
    </span>
  );
}

function RowPage({ item, editor, onChange }: { item: RowItem; editor: Editor; onChange: (source: string) => boolean }) {
  const { activePath, loadAsset } = useProjectAssetHost();
  const path = loadAsset && iframeSize(item.source) ? fittedPagePath(item.source, activePath) : null;
  const frame = <RowFrame item={item} editor={editor} onChange={onChange} />;
  return path ? <FittedPage share source={item.source} path={path} editor={editor} onChange={onChange} fallback={frame} /> : frame;
}

function RowFrame({ item, editor, onChange }: { item: RowItem; editor: Editor; onChange: (source: string) => boolean }) {
  const box = useRef<HTMLDivElement>(null);
  const size = iframeSize(item.source);
  const { dragged, grab } = useEdgeResize({
    editor,
    box,
    minWidth: 0,
    centered: false,
    onResize: ({ height }) => {
      // Published on its own, or the next gesture inside the publication delay would share its undo step.
      flushPendingEdit(editor);
      if (onChange(resizeIframe(item.source, { height }))) flushPendingEdit(editor);
    },
  });
  return (
    <div ref={box} className="lx-md-iframe" data-resizing={dragged ? "" : undefined}>
      <HtmlSandboxFrame source={item.source} size={dragged ? { height: dragged.height } : { height: size?.height, aspectRatio: size?.aspectRatio }} />
      {editor.isEditable && <ResizeHandles onGrab={grab} bottom sides={false} />}
    </div>
  );
}

export function MediaRowView({ node, editor, getPos, row, onEditSource }: Pick<NodeViewProps, "node" | "editor" | "getPos"> & { row: MediaRow; onEditSource: () => void }) {
  const { t } = useLingui();
  const editable = editor.isEditable;
  const line = useRef<HTMLDivElement>(null);
  const [sizing, setSizing] = useReducer((_shown: Sizing | null, next: Sizing | null) => next, null);
  const widths = sizing?.widths ?? row.items.map((item) => item.width);
  const itemElements = () => [...(line.current?.querySelectorAll<HTMLElement>(":scope > .lx-md-row-item") ?? [])];

  const write = (source: string) => {
    // Properties emptied on the way to a new value would stop the line being a row, and close the field being typed in.
    if (source === node.textContent || !parseRow(source)) return false;
    return onLiveNode(editor, getPos, node, (position, transaction) => transaction.replaceWith(position + 1, position + 1 + node.content.size, editor.schema.text(source)));
  };
  // A finished gesture is published on its own, or the next one inside the publication delay would share its undo step.
  const commit = (source: string) => {
    flushPendingEdit(editor);
    const written = write(source);
    if (written) flushPendingEdit(editor);
    return written;
  };
  const levelOf = (bar: number) => levelWidth(row.items.map((item) => item.width), bar, itemElements().map(ratioOf));

  const grabBar = (bar: number, event: ReactPointerEvent<HTMLElement>) => {
    const available = line.current?.getBoundingClientRect().width;
    if (event.button !== 0 || !available) return;
    // A press alone writes nothing; the first move fits a row that does not fill the line.
    const written = row.items.map((item) => item.width);
    const start = fitWidths(written);
    const level = levelOf(bar);
    const startX = event.clientX;
    let latest: Sizing = { bar, widths: written, level: null };
    setSizing(latest);
    followResize(event, "width", (move) => {
      const snap = snapWidth(start[bar]! + ((move.clientX - startX) / available) * 100, level.left);
      latest = { bar, widths: dragBar(start, bar, snap.wanted), level: snap.snapped ? (level.sameHeight ? "height" : "width") : null };
      setSizing(latest);
    }, (released) => {
      setSizing(null);
      if (released && commit(setWidths(row, latest.widths))) takeFocus(editor);
    });
  };

  const drag = (index: number, event: ReactPointerEvent<HTMLElement>) => {
    const position = getPos();
    const item = itemElements()[index];
    if (event.button !== 0 || !editable || typeof position !== "number" || !item) return;
    event.preventDefault();
    event.stopPropagation();
    beginItemDrag(editor.view, { element: item, position, kind: "media", index }, event, () => {});
  };

  const handle = (index: number, className: string, label: string, content: ReactNode) => (
    <span className={className} data-drag="" title={label} aria-label={label} onPointerDown={(event) => drag(index, event)}>{content}</span>
  );

  return (
    <div ref={line} className="lx-md-row" contentEditable={false} data-sizing={sizing ? "" : undefined}>
      {row.items.map((item, index) => {
        const picture = item.tag === "img";
        const share: CSSProperties = { flexBasis: `${widths[index]}%` };
        return (
          <Fragment key={index}>
            {index > 0 && (
              <div
                className="lx-md-row-bar"
                style={{ flexBasis: `${GAP_SHARE}%` }}
                data-active={sizing?.bar === index - 1 ? "" : undefined}
                {...(editable && {
                  role: "separator",
                  "aria-orientation": "vertical" as const,
                  "aria-label": t`Resize the two beside this line`,
                  onPointerDown: (event: ReactPointerEvent<HTMLElement>) => grabBar(index - 1, event),
                  onDoubleClick: () => {
                    const level = levelOf(index - 1).left;
                    if (commit(setWidths(row, dragBar(widths, index - 1, level)))) takeFocus(editor);
                  },
                })}
              >
                {sizing?.bar === index - 1 && sizing.level && <span className="lx-md-row-level">{sizing.level === "height" ? t`Same height` : t`Same width`}</span>}
              </div>
            )}
            <div
              className="lx-md-row-item"
              data-kind={item.tag}
              style={share}
              // A picture is dragged by itself; a page keeps its own pointer and is dragged by its handles.
              onPointerDown={picture ? (event) => {
                // The open zoom and the properties popover are portaled out, but their events still arrive here.
                const pressed = event.target as Element;
                if (event.currentTarget.contains(pressed) && !pressed.closest(".lx-md-image-toolbar")) drag(index, event);
              } : undefined}
            >
              {picture
                ? <RowImage item={item} editable={editable} onChange={(source) => write(setItem(row, index, source))} />
                : <RowPage item={item} editor={editor} onChange={(source) => write(setItem(row, index, source))} />}
              {editable && handle(index, "lx-md-row-grip", picture ? t`Move this picture` : t`Move this page`, <GripVertical aria-hidden="true" />)}
              {editable && !picture && (
                <span className="lx-md-row-tools">
                  {handle(index, "lx-md-row-tag", t`Move this page`, t`HTML`)}
                  <IconButton size="compact" tooltip={false} label={t`Edit HTML`} onClick={onEditSource}>
                    <Code aria-hidden="true" />
                  </IconButton>
                </span>
              )}
              {sizing && (index === sizing.bar || index === sizing.bar + 1) && <span className="lx-md-row-share">{widths[index]}%</span>}
            </div>
          </Fragment>
        );
      })}
      {/* Where no item carries the source button (read-only, or pictures alone), the row does. */}
      {!(editable && row.items.some((item) => item.tag === "iframe")) && (
        <span className="lx-md-row-source">
          <IconButton size="compact" tooltip={false} label={t`Edit HTML`} onClick={onEditSource}>
            <Code aria-hidden="true" />
          </IconButton>
        </span>
      )}
    </div>
  );
}
