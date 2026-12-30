/**
 * A project page an HTML block embeds: read from the project, drawn in a box
 * fitted to it (page-box.tsx), with the buttons that place it on the line and
 * open its source.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { useEffect, useReducer, type ReactNode, type PointerEvent as ReactPointerEvent } from "react";
import { useLingui } from "@lingui/react/macro";
import type { Editor } from "@tiptap/react";
import { AlignCenter, AlignLeft, AlignRight, Code } from "lucide-react";
import { htmlSourceFromDataUrl, pageDataUrl } from "../../../../canvas/html-sandbox-document";
import { IconButton } from "../../../../components/ui/icon-button";
import { useProjectAssetHost } from "../../project-image-host";
import { alignIframe, iframeAlign, iframeSize, pageWidth, resizeIframe, writtenSize, type IframeAlign } from "../iframe-source";
import { commitGesture } from "./edge-resize";
import { PageBox } from "./page-box";

/** `html` is null for a file that could not be read. */
type Loaded = { html: string | null } | null;

const replaceLoaded = (_: Loaded, next: Loaded) => next;

// Decoded here: the classic app's policy lets no script fetch a data URL.
const pageText = async (url: string) => htmlSourceFromDataUrl(await pageDataUrl(url));

export function FittedPage({ source, path, editor, share = false, onChange, onEditSource, onDragLabel, annotate, fallback }: {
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
  annotate?: ReactNode;
  /** Drawn instead where the page cannot be read, so it says so as any other frame does. */
  fallback: ReactNode;
}) {
  const { t } = useLingui();
  const { loadAsset, revision } = useProjectAssetHost();
  const [loaded, setLoaded] = useReducer(replaceLoaded, null);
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

  const commit = (next: string) => {
    if (next !== source) commitGesture(editor, () => onChange(next));
  };

  if (loaded?.html === null) return fallback;
  return (
    <PageBox
      html={loaded?.html ?? null}
      path={path}
      editor={editor}
      written={{
        width: writtenSize(source, "width"),
        height: writtenSize(source, "height"),
        aspectRatio: iframeSize(source)?.aspectRatio,
        pageWidth: pageWidth(source),
      }}
      align={align}
      share={share}
      onResize={(size) => commit(resizeIframe(source, size))}
      tools={share ? undefined : (spare) => (
        // The press stays off the block, which would open its source for it.
        <span
          className="lx-md-image-toolbar lx-md-fit-tools"
          onMouseDown={(event) => {
            event.preventDefault();
            event.stopPropagation();
          }}
        >
          {editable && spare > 8 && (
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
          {annotate}
          <IconButton size="compact" tooltip={false} label={t`Edit HTML`} onClick={onEditSource}>
            <Code aria-hidden="true" />
          </IconButton>
        </span>
      )}
    />
  );
}
