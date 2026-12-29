/**
 * A raw HTML block drawn as what it describes (R-BLK-16): the sanitized
 * markup renders in place, and the source — the block's editable text, which
 * is the file's bytes — shows while the focused editor's caret is in it. Clicking the drawing
 * or "Edit HTML" puts the caret there; "Show preview" or moving away selects
 * the block again and the drawing returns.
 *
 * The markup lives in a shadow root inside a contained box: the app's styles
 * do not reach it, its ids and `url(#…)` references stay its own, and nothing
 * it lays out (a fixed position included) can leave the box. Colours are the
 * markup's own; a drawing is not recoloured for the dark theme.
 *
 * A block that is one iframe embedding a project page is fitted to the page
 * (fitted-page.tsx). Any other lone iframe is drawn at the size its source
 * gives it and resized from its edges (R-BLK-3). Either way the new size goes
 * back into the source's own width and height.
 *
 * A block that is a row of pictures and pages is drawn side by side
 * (media-row-view.tsx).
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { useLayoutEffect, useReducer, useRef, type PointerEvent as ReactPointerEvent } from "react";
import { useLingui } from "@lingui/react/macro";
import { NodeSelection, TextSelection } from "@tiptap/pm/state";
import { NodeViewContent, NodeViewWrapper, useEditorState, type NodeViewProps } from "@tiptap/react";
import { Code, Eye } from "lucide-react";
import { IconButton } from "../../../../components/ui/icon-button";
import { markPaper, markPaperDrawing } from "../../../../lib/picture-ground";
import { useProjectAssetHost, useProjectImageReader } from "../../project-image-host";
import { iframeSize, resizeIframe, type IframeSize } from "../iframe-source";
import { parseRow } from "../media-row";
import { ResizeHandles, useEdgeResize } from "./edge-resize";
import { FittedPage } from "./fitted-page";
import { HtmlSandboxFrame } from "./html-sandbox-frame";
import { fittedPagePath } from "./fit-box";
import { MediaRowView, RowImage } from "./media-row-view";
import { htmlImage } from "../html-image";
import { PROJECT_SRC_ATTRIBUTE, sanitizeHtmlPreview } from "./html-sanitize";
import { beginItemDrag, blockDragTarget } from "../chrome/item-drag";
import { onLiveNode } from "./view-chrome";

/**
 * Markup the drawing path would strip but that is meant to run: an iframe (a
 * project page) or a script. It runs in a sandboxed frame instead.
 */
const RUNNABLE_HTML = /<(?:iframe|script)[\s>/]/i;

/**
 * Inside the shadow root: wide drawings scale down to the column instead of overflowing it. The last two rules are
 * picture-ground.css for the pictures and drawings in here, which its selectors cannot reach.
 */
/* eslint-disable lingui/no-unlocalized-strings -- a stylesheet */
const SHADOW_STYLE = ":host{display:block}svg,img{max-width:100%;height:auto}table{border-collapse:collapse}"
  + "svg,img{mix-blend-mode:var(--picture-blend)}[data-paper]{filter:var(--paper-filter);mix-blend-mode:var(--paper-blend)}";
/* eslint-enable lingui/no-unlocalized-strings */

function HtmlSurface({ source, emptyLabel, tooComplexLabel }: { source: string; emptyLabel: string; tooComplexLabel: string }) {
  const host = useRef<HTMLDivElement>(null);
  const readImage = useProjectImageReader();
  useLayoutEffect(() => {
    const element = host.current;
    if (!element) return;
    const root = element.shadowRoot ?? element.attachShadow({ mode: "open" });
    const preview = sanitizeHtmlPreview(source);
    const fragment = preview?.kind === "drawn" ? preview.fragment : null;
    const style = document.createElement("style");
    style.textContent = SHADOW_STYLE;
    // Markup that draws nothing visible (or is refused as too costly) says so instead of leaving a blank box.
    const frame = element.parentElement;
    frame?.toggleAttribute("data-blank", !fragment?.textContent?.trim() && !fragment?.querySelector("svg, img, hr, table"));
    frame?.setAttribute("data-empty-label", preview?.kind === "too-complex" ? tooComplexLabel : emptyLabel);
    // Named so that a list item can drop the space above it (lattice-visual-blocks.css).
    fragment?.firstElementChild?.setAttribute("part", "lead");
    root.replaceChildren(style, ...(fragment ? [fragment] : []));
    element.toggleAttribute("data-pictures", Boolean(root.querySelector("svg, img")));
    for (const drawing of root.querySelectorAll<SVGSVGElement>("svg")) {
      if (!drawing.parentElement?.closest("svg")) markPaperDrawing(drawing);
    }
    for (const image of root.querySelectorAll("img")) image.addEventListener("load", () => markPaper(image));
    // Project images arrive after the markup is drawn; a file that cannot be read leaves the alt text.
    let current = true;
    for (const image of root.querySelectorAll<HTMLImageElement>(`img[${PROJECT_SRC_ATTRIBUTE}]`)) {
      image.setAttribute("data-loading", "");
      void readImage(image.getAttribute(PROJECT_SRC_ATTRIBUTE)!).then((dataUrl) => {
        if (current && dataUrl) image.src = dataUrl;
        image.removeAttribute("data-loading");
      });
    }
    return () => { current = false; };
  }, [emptyLabel, readImage, source, tooComplexLabel]);
  return <div ref={host} className="lx-md-html-surface" data-lattice-html-preview="" />;
}

const MIN_IFRAME_WIDTH = 160;

function ResizableIframe({ node, editor, getPos, size }: Pick<NodeViewProps, "node" | "editor" | "getPos"> & { size: IframeSize }) {
  const source = node.textContent;
  const box = useRef<HTMLDivElement>(null);
  const { dragged, grab } = useEdgeResize({
    editor,
    box,
    minWidth: MIN_IFRAME_WIDTH,
    centered: true,
    reflows: true,
    onResize: ({ edge, width, height, fullLine }) => onLiveNode(editor, getPos, node, (position, transaction) => {
      // A box dragged to the whole line keeps to it as the window changes, as `100%` says.
      const resized = resizeIframe(source, edge === "bottom" ? { height } : { width: fullLine ? "100%" : width });
      return transaction.replaceWith(position + 1, position + 1 + node.content.size, editor.schema.text(resized));
    }),
  });
  return (
    <div ref={box} className="lx-md-iframe" style={{ width: dragged?.width ?? size.width }} data-resizing={dragged ? "" : undefined}>
      <HtmlSandboxFrame source={source} size={dragged ? { height: dragged.height } : { height: size.height, aspectRatio: size.aspectRatio }} />
      {editor.isEditable && <ResizeHandles onGrab={grab} bottom />}
    </div>
  );
}

export function HtmlBlockView({ node, editor, getPos }: NodeViewProps) {
  const { t } = useLingui();
  const editable = editor.isEditable;
  const source = node.textContent;
  const iframe = iframeSize(source);
  const row = parseRow(source);
  const { activePath, loadAsset } = useProjectAssetHost();
  const page = !row && iframe && loadAsset ? fittedPagePath(source, activePath) : null;
  // A block edited down to one <img> is an image node only once the file is read again; until then it is drawn as the
  // picture it will be, not in the shadow root, where no drag finds it and a network source is stripped.
  const lone = row ? null : htmlImage(source);
  // A read-only view has no caret to follow, so its source is a plain toggle.
  const [readOnlySource, setReadOnlySource] = useReducer((_shown: boolean, next: boolean) => next, false);
  const caretInside = useEditorState({
    editor,
    selector: ({ editor: current }) => {
      // Only a focused editor's caret counts: a file that opens on a figure shows the figure.
      if (!current?.isEditable || !current.isFocused) return false;
      const position = getPos();
      if (typeof position !== "number") return false;
      const { selection, doc } = current.state;
      const size = doc.nodeAt(position)?.nodeSize ?? 0;
      return !(selection instanceof NodeSelection) && selection.from > position && selection.to < position + size;
    },
  });
  const sourceShown = !source.trim() || (editable ? caretInside : readOnlySource);

  const editSource = () => {
    if (!editable) {
      setReadOnlySource(true);
      return;
    }
    const position = getPos();
    if (typeof position !== "number") return;
    editor.chain().focus().command(({ tr }) => {
      tr.setSelection(TextSelection.create(tr.doc, position + 1));
      return true;
    }).run();
  };
  const showPreview = () => {
    if (!editable) {
      setReadOnlySource(false);
      return;
    }
    const position = getPos();
    if (typeof position !== "number") return;
    editor.chain().focus().setNodeSelection(position).run();
  };

  const dragBlock = (event: ReactPointerEvent<HTMLElement>) => {
    const position = getPos();
    if (event.button !== 0 || !editable || typeof position !== "number") return;
    event.preventDefault();
    const target = blockDragTarget(editor.view, position);
    if (target) beginItemDrag(editor.view, target, event, () => {});
  };

  return (
    <NodeViewWrapper className="lx-md-raw" data-kind="html" data-preview={!sourceShown} data-row={(row && !sourceShown) || undefined} data-fitted={(page && !sourceShown) || undefined} role="group" aria-label={t`HTML`}>
      {/* A row and a fitted page carry their own buttons; the header would lie over them. */}
      {((!row && !page) || sourceShown) && <span className="lx-md-raw-header" contentEditable={false}>
        <span
          className="lx-md-raw-label"
          data-drag={editable || undefined}
          onPointerDown={dragBlock}
        >
          {t`HTML`}
        </span>
        {source.trim() && (
          <IconButton
            size="compact"
            tooltip={false}
            className="lx-md-raw-toggle"
            label={sourceShown ? t`Show preview` : t`Edit HTML`}
            onClick={sourceShown ? showPreview : editSource}
          >
            {sourceShown ? <Eye aria-hidden="true" /> : <Code aria-hidden="true" />}
          </IconButton>
        )}
      </span>}
      {!sourceShown && row && <MediaRowView node={node} editor={editor} getPos={getPos} row={row} onEditSource={editSource} />}
      {!sourceShown && !row && (
        <div
          className="lx-md-html-preview"
          contentEditable={false}
          onMouseDown={(event) => {
            // A <summary> still opens its <details>; anywhere else edits the source.
            if (event.button !== 0 || event.nativeEvent.composedPath().some((target) => (target as Element).localName === "summary")) return;
            event.preventDefault();
            editSource();
          }}
        >
          {lone
            ? (
              <div className="lx-md-lone-picture" data-sized={lone.attrs?.width != null || undefined} style={{ width: lone.attrs?.width ?? undefined }}>
                <RowImage item={{ tag: "img", source: source.trim(), from: 0, width: 0 }} editable={false} sized={lone.attrs?.width != null} onChange={() => {}} />
              </div>
            )
            : page
            ? (
              <FittedPage
                source={source}
                path={page}
                editor={editor}
                onChange={(next) => onLiveNode(editor, getPos, node, (position, transaction) => transaction.replaceWith(position + 1, position + 1 + node.content.size, editor.schema.text(next)))}
                onEditSource={editSource}
                onDragLabel={dragBlock}
                fallback={<ResizableIframe node={node} editor={editor} getPos={getPos} size={iframe!} />}
              />
            )
            : iframe
            ? <ResizableIframe node={node} editor={editor} getPos={getPos} size={iframe} />
            : RUNNABLE_HTML.test(source)
              ? <HtmlSandboxFrame source={source} />
              : <HtmlSurface source={source} emptyLabel={t`Nothing to show`} tooComplexLabel={t`Too complex to preview`} />}
        </div>
      )}
      <NodeViewContent<"pre"> as="pre" className="lx-md-raw-source" spellCheck={false} hidden={!sourceShown} />
    </NodeViewWrapper>
  );
}
