import fitBridge from "./html-fit-bridge.js?raw";
import { documentRelativeProjectPath } from "../project/document-relative-path";

/** Messages between a sandboxed HTML frame and the app; the frame's origin is opaque, so these are its only channel. */
export const HTML_PREVIEW_OPEN_EXTERNAL = "lattice:html-preview-open-external";
export const HTML_PREVIEW_SCROLL = "lattice:html-preview-scroll";
export const HTML_PREVIEW_SET_SCROLL_TOP = "lattice:html-preview-set-scroll-top";
export const HTML_PREVIEW_SET_ZOOM = "lattice:html-preview-set-zoom";
/** A frame's report of its page's size and ground, and the app's theme and line width going back. */
export const HTML_EMBED_FIT = "lattice:html-embed-fit";
/** On an iframe in a note: how wide its page was laid out, in the page's own pixels, when the reader resized it. */
export const EMBED_PAGE_WIDTH = "data-page-width";
/** The room left around an embedded page's content, in CSS pixels. */
const HTML_EMBED_PADDING = 8;

const HTML_PREVIEW_SCROLLBAR_STYLES = `
@media (pointer: fine) {
  html, body { scrollbar-width: none; }
  html::-webkit-scrollbar, body::-webkit-scrollbar { display: none; width: 0; height: 0; }
}`;

/**
 * A file that paints itself pure white gets the app's paper instead, in the
 * viewer only: any other ground is the author's, and a dark app does not darken
 * it. Read again when the page restyles itself. The native app's viewer page
 * holds a copy (gpui assets/islands/html-preview).
 */
/* eslint-disable lingui/no-unlocalized-strings -- script and stylesheet injected into the preview frame */
const HTML_PREVIEW_PAPER_STYLES = "@media screen { [data-lattice-paper] { background-color: #fafafa !important; } }";
const HTML_PREVIEW_PAPER_SCRIPT = `(()=>{const marked="data-lattice-paper";const apply=()=>{for(const element of [document.documentElement,document.body]){element.removeAttribute(marked);const style=getComputedStyle(element);if(style.backgroundImage==="none"&&style.backgroundColor==="rgb(255, 255, 255)")element.setAttribute(marked,"")}};apply();addEventListener("load",apply);matchMedia("(prefers-color-scheme: dark)").addEventListener("change",apply);const watch=new MutationObserver(apply);for(const element of [document.documentElement,document.body])watch.observe(element,{attributeFilter:["class","style","data-theme"]})})();`;
/* eslint-enable lingui/no-unlocalized-strings */

export function htmlPreviewProjectPath(target: string, documentPath: string): string | null {
  const rawPath = target.trim().split(/[?#]/, 1)[0];
  if (!rawPath || rawPath.startsWith("//") || /^[a-z][a-z\d+.-]*:/i.test(rawPath)) return null;
  let decoded: string;
  try {
    decoded = decodeURIComponent(rawPath).replace(/\\/g, "/");
  } catch {
    return null;
  }
  return documentRelativeProjectPath(decoded, documentPath);
}

/**
 * An embedded page is inlined as its text. The Tauri app's loader hands that
 * over as a data URL; the native app's hands over an asset URL to read.
 */
export async function pageDataUrl(url: string): Promise<string> {
  if (url.startsWith("data:")) return url;
  const response = await fetch(url);
  if (!response.ok) throw new Error(`${response.status}`);
  // eslint-disable-next-line lingui/no-unlocalized-strings -- a data URL, not words anyone reads
  return `data:text/html;charset=utf-8,${encodeURIComponent(await response.text())}`;
}

export function htmlSourceFromDataUrl(dataUrl: string): string | null {
  const comma = dataUrl.indexOf(",");
  if (comma < 0) return null;
  const metadata = dataUrl.slice(0, comma).split(";");
  if (metadata.shift()?.toLocaleLowerCase() !== "data:text/html") return null;
  const payload = dataUrl.slice(comma + 1);
  try {
    if (!metadata.some((part) => part.toLocaleLowerCase() === "base64")) return decodeURIComponent(payload);
    const binary = atob(payload);
    return new TextDecoder().decode(Uint8Array.from(binary, (character) => character.charCodeAt(0)));
  } catch {
    return null;
  }
}

/** Project images, and project HTML the document embeds in iframes, that the preview must inline. */
export function referencedProjectResources(source: string, path: string): Set<string> {
  const document = new DOMParser().parseFromString(source, "text/html");
  const projectPaths = new Set<string>();
  for (const element of document.querySelectorAll("img[src], iframe[src]")) {
    const projectPath = htmlPreviewProjectPath(element.getAttribute("src") ?? "", path);
    const inlined = element.localName === "img" || projectPath?.toLocaleLowerCase().endsWith(".html");
    if (projectPath && inlined) projectPaths.add(projectPath);
  }
  return projectPaths;
}

/**
 * The sandboxed srcdoc for an authored HTML file: project resources inlined,
 * relative links disabled, and bridge scripts for scrolling and zoom, since the
 * opaque-origin frame is otherwise unreachable from the host. An "embedded"
 * document (HTML inside a Markdown file) reports its content height instead,
 * so the host can size the frame to it and leave scrolling to the page. An
 * "iframe" document is one authored iframe, which fills a frame the host has
 * sized as its source asks: its own size is left out, so a resize changes the
 * host's box alone and never reloads the page in it. An "embedded" page draws
 * no scrollbar anywhere in it.
 */
export function buildPreviewDocument(
  source: string,
  path: string,
  resources: Map<string, string | null>,
  relativeLinkTitle: string,
  mode: "page" | "embedded" | "iframe" = "page",
  unreadableText: (projectPath: string) => string = (projectPath) => projectPath,
): string {
  const document = new DOMParser().parseFromString(source, "text/html");
  const resourceAt = (src: string) => {
    const projectPath = htmlPreviewProjectPath(src, path);
    return projectPath ? resources.get(projectPath) : undefined;
  };
  // A page that could not be read says so where it would have been, rather than leaving its frame blank.
  const showUnreadable = (frame: HTMLIFrameElement, projectPath: string) => {
    const notice = document.createElement("p");
    notice.dataset.latticePreview = "unreadable";
    notice.setAttribute("style", "font:small/1.5 -apple-system,system-ui,sans-serif;color:#8a8a8a;overflow-wrap:anywhere");
    notice.textContent = unreadableText(projectPath);
    frame.replaceWith(notice);
  };
  const inject = (parent: HTMLElement, tag: "style" | "script", name: string, text: string) => {
    const element = document.createElement(tag);
    element.dataset.latticePreview = name;
    element.textContent = text;
    parent.append(element);
  };
  for (const image of document.querySelectorAll<HTMLImageElement>("img[src]")) {
    const dataUrl = resourceAt(image.getAttribute("src") ?? "");
    if (dataUrl) image.setAttribute("src", dataUrl);
  }
  for (const frame of document.querySelectorAll<HTMLIFrameElement>("iframe[src]")) {
    const frameSource = frame.getAttribute("src") ?? "";
    const dataUrl = resourceAt(frameSource);
    if (dataUrl === null) {
      showUnreadable(frame, htmlPreviewProjectPath(frameSource, path)!);
      continue;
    }
    const embeddedHtml = htmlSourceFromDataUrl(frameSource) ?? (dataUrl ? htmlSourceFromDataUrl(dataUrl) : null);
    if (embeddedHtml == null) continue;
    frame.removeAttribute("src");
    frame.srcdoc = embeddedHtml;
    // The outer preview is already opaque-origin sandboxed. Reassert the
    // boundary on authored child frames so they cannot opt themselves into
    // same-origin access while retaining interactive Plotly scripts.
    frame.setAttribute("sandbox", "allow-scripts");
    frame.setAttribute("referrerpolicy", "no-referrer");
  }
  for (const base of document.querySelectorAll("base")) base.remove();
  const isolatedBase = document.createElement("base");
  isolatedBase.href = "about:blank";
  document.head.prepend(isolatedBase);
  if (mode === "page") {
    inject(document.head, "style", "scrollbar", HTML_PREVIEW_SCROLLBAR_STYLES);
    inject(document.head, "style", "paper", HTML_PREVIEW_PAPER_STYLES);
    inject(document.body, "script", "paper-bridge", HTML_PREVIEW_PAPER_SCRIPT);
  }
  if (mode === "iframe") {
    const frame = document.querySelector("iframe")!;
    frame.removeAttribute("width");
    frame.removeAttribute("height");
    frame.removeAttribute(EMBED_PAGE_WIDTH);
    // Written over its own style, which would beat a stylesheet and could place it anywhere.
    Object.assign(frame.style, { position: "fixed", inset: "0", width: "100%", height: "100%", margin: "0", boxSizing: "border-box" });
  }
  for (const link of document.querySelectorAll<HTMLAnchorElement>("a[href]")) {
    const href = link.getAttribute("href")?.trim() ?? "";
    if (/^(?:#|\/\/|[a-z][a-z0-9+.-]*:)/i.test(href)) continue;
    link.removeAttribute("href");
    if (!link.title) link.title = relativeLinkTitle;
  }
  /* eslint-disable lingui/no-unlocalized-strings -- script source and markup injected into the preview frame */
  inject(document.body, "script", "fragment-navigation", `document.addEventListener("click",(event)=>{const link=event.target instanceof Element?event.target.closest("a[href]"):null;if(!link||event.defaultPrevented||event.button!==0||event.metaKey||event.ctrlKey||event.shiftKey||event.altKey)return;const href=link.getAttribute("href");if(!href)return;if(/^(?:https?:|mailto:)/i.test(href)){event.preventDefault();parent.postMessage({type:${JSON.stringify(HTML_PREVIEW_OPEN_EXTERNAL)},href},"*");return}if(href==="#"||!href.startsWith("#"))return;let id;try{id=decodeURIComponent(href.slice(1))}catch{return}const target=document.getElementById(id);if(!target)return;event.preventDefault();target.scrollIntoView()});`);
  if (mode === "embedded") {
    // Outside any pointer query: a view that matches none would keep the room a scrollbar takes.
    document.documentElement.dataset.latticeEmbed = "";
    inject(document.head, "style", "scrollbar", "[data-lattice-embed],[data-lattice-embed] *{scrollbar-width:none!important}[data-lattice-embed]::-webkit-scrollbar,[data-lattice-embed] ::-webkit-scrollbar{display:none!important;width:0;height:0}");
    inject(document.body, "script", "fit-bridge", `(${fitBridge})(${JSON.stringify(HTML_EMBED_FIT)},${HTML_EMBED_PADDING})`);
  } else if (mode === "page") inject(document.body, "script", "scrollbar-bridge", `(()=>{const type=${JSON.stringify(HTML_PREVIEW_SCROLL)};const scrollType=${JSON.stringify(HTML_PREVIEW_SET_SCROLL_TOP)};const zoomType=${JSON.stringify(HTML_PREVIEW_SET_ZOOM)};let frame=0;const send=()=>{frame=0;const root=document.scrollingElement||document.documentElement;parent.postMessage({type,clientHeight:root.clientHeight,scrollHeight:root.scrollHeight,scrollTop:root.scrollTop},"*")};const schedule=()=>{if(!frame)frame=requestAnimationFrame(send)};window.addEventListener("scroll",schedule,{passive:true});window.addEventListener("resize",schedule,{passive:true});window.addEventListener("message",(event)=>{if(event.source!==parent||!event.data)return;const root=document.scrollingElement||document.documentElement;if(event.data.type===scrollType&&typeof event.data.scrollTop==="number")root.scrollTop=event.data.scrollTop;else if(event.data.type===zoomType&&typeof event.data.scale==="number"&&event.data.scale>0)document.documentElement.style.zoom=String(event.data.scale);else return;schedule()});new ResizeObserver(schedule).observe(document.documentElement);new ResizeObserver(schedule).observe(document.body);new MutationObserver(schedule).observe(document.documentElement,{attributes:true,childList:true,subtree:true});schedule()})();`);
  return `<!doctype html>${document.documentElement.outerHTML}`;
  /* eslint-enable lingui/no-unlocalized-strings */
}

/** The http, https or mailto link a frame asked the app to open, or null for any other message. */
export function externalUrlFromFrameMessage(data: unknown): URL | null {
  if (!data || typeof data !== "object") return null;
  const { type, href } = data as { type?: unknown; href?: unknown };
  if (type !== HTML_PREVIEW_OPEN_EXTERNAL || typeof href !== "string") return null;
  try {
    const url = new URL(href);
    return ["http:", "https:", "mailto:"].includes(url.protocol) ? url : null;
  } catch {
    return null;
  }
}
