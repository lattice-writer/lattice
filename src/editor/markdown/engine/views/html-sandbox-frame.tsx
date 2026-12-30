/**
 * Runnable HTML inside a Markdown document: the same opaque-origin sandboxed
 * frame an .html file previews in (scripts allowed, no access to the app or
 * the project), with project images and project .html pages inlined. Its host
 * draws it: at the size a source that is one iframe gives it (sized-frame.tsx),
 * or at the one the page reports (page-box.tsx).
 */
import { useEffect, useLayoutEffect, useMemo, useReducer, useRef, type CSSProperties } from "react";
import { useLingui } from "@lingui/react/macro";
import { openUrl } from "@tauri-apps/plugin-opener";
import { buildPreviewDocument, externalUrlFromFrameMessage, HTML_EMBED_FIT, pageDataUrl, referencedProjectResources } from "../../../../canvas/html-sandbox-document";
import { useProjectAssetHost } from "../../project-image-host";
import { useDarkPage } from "./use-dark-page";

/** The least room for the line saying a page could not be read. An odd number, so the line is not taken for one as tall as its frame. */
const NOTICE_HEIGHT = 97;

/** `dataUrl` is null for a file that could not be read. */
type LoadedResource = { projectPath: string; dataUrl: string | null };

const isPage = (projectPath: string) => projectPath.toLocaleLowerCase().endsWith(".html");

const withResource = (current: Map<string, string | null>, { projectPath, dataUrl }: LoadedResource) => {
  // An image that fails a re-read keeps the bytes it has; a page says it cannot be read.
  const next = dataUrl ?? (isPage(projectPath) ? null : current.get(projectPath) ?? null);
  return current.get(projectPath) === next ? current : new Map(current).set(projectPath, next);
};
/** What a page says of itself (html-fit-bridge.js). `natural` is null until it has been measured. */
export type FrameFit = {
  ground: "light" | "dark" | "none" | "own";
  natural: number | null;
  measureAt: number;
  height: number;
  /** The page is as tall as whatever frame it is given, so it has no height of its own. */
  fills: boolean;
  /** Something is scrolled out of sight below. */
  more: boolean;
  dark: boolean;
};

const FIT_KEYS = ["ground", "natural", "measureAt", "height", "fills", "more", "dark"] as const;
const replaceFit = (current: FrameFit | null, next: FrameFit) => (current && FIT_KEYS.every((key) => current[key] === next[key]) ? current : next);
const replaceLoaded = (_: string, next: string) => next;

export function HtmlSandboxFrame({ source, path, size, room, fit }: {
  source: string;
  /** The file `source` is, when it is not the document itself; its links and pictures are read from there. */
  path?: string;
  /** How a source that is one iframe is drawn. */
  size?: CSSProperties;
  /** The height a scaled `size` takes as drawn, since it is out of the flow (scaledFrame, fit-box.ts). */
  room?: string | number;
  /** A host that sizes the frame to the page itself: it hears each report, draws the frame, and gives the width to measure at. */
  fit?: { style: CSSProperties; line: number | null; onFit: (next: FrameFit) => void };
}) {
  const { t } = useLingui();
  const { activePath, loadAsset, revision } = useProjectAssetHost();
  const documentPath = path ?? activePath;
  const [resources, addResource] = useReducer(withResource, null, () => new Map<string, string | null>());
  const [page, setPage] = useReducer(replaceFit, null);
  const [loadedHtml, setLoadedHtml] = useReducer(replaceLoaded, "");
  const frame = useRef<HTMLIFrameElement>(null);
  const referenced = useMemo(() => [...referencedProjectResources(source, documentPath)], [documentPath, source]);
  const dark = useDarkPage();
  const hear = useRef(fit?.onFit);

  useEffect(() => {
    hear.current = fit?.onFit;
  });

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

  // Subscribed as the frame is committed: a report sent before a passive effect ran would be lost, and a page at rest sends no other.
  useLayoutEffect(() => {
    const handleMessage = (event: MessageEvent<unknown>) => {
      if (event.source !== frame.current?.contentWindow) return;
      const data = event.data as (Partial<FrameFit> & { type?: unknown }) | null;
      if (data?.type === HTML_EMBED_FIT) {
        if (typeof data.height !== "number" || !Number.isFinite(data.height)) return;
        setPage(data as FrameFit);
        hear.current?.(data as FrameFit);
        return;
      }
      const url = externalUrlFromFrameMessage(data);
      if (url) void openUrl(url).catch(() => undefined);
    };
    window.addEventListener("message", handleMessage);
    return () => window.removeEventListener("message", handleMessage);
  }, []);

  // A page starts light; one that reports the other theme, or has just loaded, is told.
  const told = page?.dark ?? false;
  useEffect(() => {
    if (told !== dark) frame.current?.contentWindow?.postMessage({ type: HTML_EMBED_FIT, dark }, "*");
  }, [dark, told, loadedHtml]);
  const line = fit?.line ?? null;
  useEffect(() => {
    if (line !== null) frame.current?.contentWindow?.postMessage({ type: HTML_EMBED_FIT, line }, "*");
  }, [line]);

  // The line saying a page could not be read is as tall as itself, not as the page would have been, and is not scaled.
  const unreadable = referenced.some((projectPath) => isPage(projectPath) && resources.get(projectPath) === null);
  const iframe = unreadable ? undefined : size;
  const mode = iframe ? "iframe" : "embedded";
  const html = useMemo(
    () => buildPreviewDocument(source, documentPath, resources, t`Relative project links are unavailable in this preview`, mode, (path) => t`Could not read ${path}`),
    [documentPath, mode, resources, source, t],
  );
  // Export PDF waits for this (print-drawn.ts).
  const loading = Boolean(loadAsset && referenced.some((projectPath) => !resources.has(projectPath))) || loadedHtml !== html
    || Boolean(fit && page?.natural == null);

  const drawn = (
    <iframe
      ref={frame}
      className="lx-md-html-frame"
      title={t`HTML preview`}
      sandbox="allow-scripts"
      referrerPolicy="no-referrer"
      srcDoc={html}
      data-loading={loading || undefined}
      data-unreadable={unreadable || undefined}
      data-ground={iframe ? undefined : page?.ground}
      onLoad={() => setLoadedHtml(html)}
      style={iframe ?? fit?.style ?? { height: Math.max(NOTICE_HEIGHT, page?.height ?? 0) }}
    />
  );
  return size ? <div style={{ height: iframe && room }}>{drawn}</div> : drawn;
}
