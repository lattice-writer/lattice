/**
 * Runnable HTML inside a Markdown document: the same opaque-origin sandboxed
 * frame an .html file previews in (scripts allowed, no access to the app or
 * the project), with project images and project .html pages inlined, sized to
 * its content, or to `size` when the source is one iframe (iframe-source.ts).
 * Used by ```html code blocks and by HTML blocks that hold an iframe or a
 * script.
 */
import { useEffect, useMemo, useReducer, useRef, type CSSProperties } from "react";
import { useLingui } from "@lingui/react/macro";
import { openUrl } from "@tauri-apps/plugin-opener";
import { buildPreviewDocument, externalUrlFromFrameMessage, HTML_EMBED_HEIGHT, referencedProjectResources } from "../../../../canvas/html-sandbox-document";
import { useProjectAssetHost } from "../../project-image-host";

const INITIAL_HEIGHT = 96;
/** Taller pages scroll inside the frame; an unbounded frame would push the rest of the document away. */
const MAX_HEIGHT = 1600;

/** `dataUrl` is null for a file that could not be read. */
type LoadedResource = { projectPath: string; dataUrl: string | null };

const isPage = (projectPath: string) => projectPath.toLocaleLowerCase().endsWith(".html");

const withResource = (current: Map<string, string | null>, { projectPath, dataUrl }: LoadedResource) => {
  // An image that fails a re-read keeps the bytes it has; a page says it cannot be read.
  const next = dataUrl ?? (isPage(projectPath) ? null : current.get(projectPath) ?? null);
  return current.get(projectPath) === next ? current : new Map(current).set(projectPath, next);
};
const replaceHeight = (_: number, next: number) => next;
const replaceLoaded = (_: string, next: string) => next;

/**
 * An embedded page is inlined as its text. The Tauri app's loader hands that
 * over as a data URL; the native app's hands over an asset URL to read.
 */
async function pageDataUrl(url: string): Promise<string> {
  if (url.startsWith("data:")) return url;
  const response = await fetch(url);
  if (!response.ok) throw new Error(`${response.status}`);
  // eslint-disable-next-line lingui/no-unlocalized-strings -- a data URL, not words anyone reads
  return `data:text/html;charset=utf-8,${encodeURIComponent(await response.text())}`;
}

export function HtmlSandboxFrame({ source, size }: { source: string; size?: Pick<CSSProperties, "height" | "aspectRatio"> }) {
  const { t } = useLingui();
  const { activePath, loadAsset, revision } = useProjectAssetHost();
  const [resources, addResource] = useReducer(withResource, null, () => new Map<string, string | null>());
  const [height, setHeight] = useReducer(replaceHeight, INITIAL_HEIGHT);
  const [loadedHtml, setLoadedHtml] = useReducer(replaceLoaded, "");
  const frame = useRef<HTMLIFrameElement>(null);
  const referenced = useMemo(() => [...referencedProjectResources(source, activePath)], [activePath, source]);

  useEffect(() => {
    if (!loadAsset) return;
    let cancelled = false;
    for (const projectPath of referenced) {
      void loadAsset(projectPath)
        .then((url) => (url && isPage(projectPath) ? pageDataUrl(url) : url))
        .catch(() => null)
        .then((dataUrl) => {
          if (!cancelled) addResource({ projectPath, dataUrl });
        });
    }
    return () => { cancelled = true; };
  }, [loadAsset, referenced, revision]);

  useEffect(() => {
    const handleMessage = (event: MessageEvent<unknown>) => {
      if (event.source !== frame.current?.contentWindow) return;
      const data = event.data as { type?: unknown; height?: unknown } | null;
      if (data?.type === HTML_EMBED_HEIGHT && typeof data.height === "number" && Number.isFinite(data.height)) {
        setHeight(Math.min(MAX_HEIGHT, Math.max(INITIAL_HEIGHT, Math.ceil(data.height))));
        return;
      }
      const url = externalUrlFromFrameMessage(data);
      if (url) void openUrl(url).catch(() => undefined);
    };
    window.addEventListener("message", handleMessage);
    return () => window.removeEventListener("message", handleMessage);
  }, []);

  // The line saying a page could not be read is as tall as itself, not as the page would have been.
  const unreadable = referenced.some((path) => isPage(path) && resources.get(path) === null);
  const iframe = unreadable ? undefined : size;
  const mode = iframe ? "iframe" : "embedded";
  const html = useMemo(
    () => buildPreviewDocument(source, activePath, resources, t`Relative project links are unavailable in this preview`, mode, (path) => t`Could not read ${path}`),
    [activePath, mode, resources, source, t],
  );
  // Export PDF waits for this (print-drawn.ts).
  const loading = Boolean(loadAsset && referenced.some((path) => !resources.has(path))) || loadedHtml !== html;

  return (
    <iframe
      ref={frame}
      className="lx-md-html-frame"
      title={t`HTML preview`}
      sandbox="allow-scripts"
      referrerPolicy="no-referrer"
      srcDoc={html}
      data-loading={loading || undefined}
      data-unreadable={unreadable || undefined}
      onLoad={() => setLoadedHtml(html)}
      style={iframe ?? { height }}
    />
  );
}
