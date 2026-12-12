/**
 * In Lattice Beta, the page's side of the input-method trace
 * (`gpui/crates/lattice-webview/src/ime_trace.rs`): what the page's editor
 * does while the input method composes. From each composition's start to
 * {@link TAIL_MS} after its end, it records the composition and input events
 * and every change to the editor's DOM, and posts them to the host
 * (`island:ime-trace`), which logs them beside the input method's own calls.
 * Read together, they name the code that replaces the marked text when a
 * commit doubles it.
 *
 * A record holds lengths, offsets and node kinds (a tag and its classes, a
 * text node's length), never a character of the page's text, and the host
 * writes each line from the fields it knows (`ime_trace/page.rs`). Off
 * unless the host's init script sets `window.__latticeImeTrace`, which it
 * does only in Lattice Beta and only for Lattice's own pages.
 */
import type { LatticeHost } from "./host";

declare global {
  interface Window {
    __latticeImeTrace?: boolean;
  }
}

/** How long after a composition ends its editor is still traced, in milliseconds. */
export const TAIL_MS = 1000;
/** The most records one composition sends; the rest are counted in a `cut` record. */
const MAX_RECORDS = 300;
/** The most nodes on each side of one change, and classes of one node, that are recorded. */
const MAX_LISTED = 8;

/** A node by its kind: `#text` with its length, or its tag with its classes. */
type NodeKind = {
  node: string;
  classes?: string[];
  /** A text node's length, in UTF-16 units. */
  length?: number;
  /** `contenteditable="false"`: a widget, not text. */
  uneditable?: true;
  /** It is, or holds, the text node the marked text was last seen in. */
  composing?: true;
};

/** The selection's anchor: its node, its offset there, and the UTF-16 units of the editor's text before it. */
type Caret = { node: NodeKind; offset: number; position: number };

type Body =
  | { event: "compositionstart" | "compositionupdate" | "compositionend"; data: number; caret: Caret | null }
  | { event: "beforeinput" | "input"; input: string; data: number | null; composing: boolean; caret: Caret | null }
  | { event: "childList"; target: NodeKind; depth: number | null; removed: NodeKind[]; added: NodeKind[]; more: number }
  | { event: "characterData"; target: NodeKind; depth: number | null; old: number }
  | { event: "attributes"; target: NodeKind; depth: number | null; attribute: string }
  /** `kept`: whether the text node the marked text was last seen in is still in the editor; null when none was seen. */
  | { event: "settled"; caret: Caret | null; kept: boolean | null }
  | { event: "cut"; dropped: number };

/** One record: its number and time in the page (`performance.now()`, to a tenth of a millisecond), and what happened. */
export type TraceRecord = { seq: number; at: number } & Body;

/** One composition's trace, from its start to the tail after its end. */
type Session = {
  root: Element;
  observer: MutationObserver;
  /** The text node the marked text was last seen in. */
  marked: Text | null;
  sent: number;
  dropped: number;
  tail: ReturnType<typeof setTimeout> | null;
};

/**
 * Trace the compositions of every editor in `doc`, passing each microtask's
 * records to `post`. Returns the way to stop, which settles a trace still open.
 */
export function traceCompositions(doc: Document, post: (records: TraceRecord[]) => void): () => void {
  let session: Session | null = null;
  let seq = 0;
  let pending: TraceRecord[] = [];

  const flush = () => {
    const records = pending;
    pending = [];
    if (records.length > 0) post(records);
  };

  const push = (body: Body) => {
    if (pending.length === 0) queueMicrotask(flush);
    seq += 1;
    pending.push({ seq, at: Math.round(performance.now() * 10) / 10, ...body });
  };

  const record = (current: Session, body: Body) => {
    if (current.sent >= MAX_RECORDS) {
      current.dropped += 1;
      return;
    }
    current.sent += 1;
    push(body);
  };

  // Mutation records arrive a microtask after the change; taking them before
  // each event keeps the trace in the order things happened.
  const takeMutations = (current: Session) => {
    for (const mutation of current.observer.takeRecords()) recordMutation(current, mutation);
  };

  const recordMutation = (current: Session, mutation: MutationRecord) => {
    const target = kindOf(mutation.target, current.marked);
    const depth = depthOf(mutation.target, current.root);
    if (mutation.type === "childList") {
      const removed = [...mutation.removedNodes];
      const added = [...mutation.addedNodes];
      const listed = (nodes: Node[]) => nodes.slice(0, MAX_LISTED).map((node) => kindOf(node, current.marked));
      const more = Math.max(0, removed.length - MAX_LISTED) + Math.max(0, added.length - MAX_LISTED);
      record(current, { event: "childList", target, depth, removed: listed(removed), added: listed(added), more });
    } else if (mutation.type === "characterData") {
      record(current, { event: "characterData", target, depth, old: mutation.oldValue?.length ?? 0 });
    } else {
      record(current, { event: "attributes", target, depth, attribute: mutation.attributeName ?? "" });
    }
  };

  const noteMarked = (current: Session) => {
    const anchor = doc.getSelection()?.anchorNode;
    if (anchor && anchor.nodeType === Node.TEXT_NODE && current.root.contains(anchor)) {
      current.marked = anchor as Text;
    }
  };

  const settle = () => {
    const current = session;
    if (!current) return;
    session = null;
    if (current.tail !== null) clearTimeout(current.tail);
    takeMutations(current);
    current.observer.disconnect();
    if (current.dropped > 0) push({ event: "cut", dropped: current.dropped });
    const kept = current.marked ? current.root.contains(current.marked) : null;
    push({ event: "settled", caret: caretOf(doc, current.root, current.marked), kept });
  };

  /** The open trace `event` belongs to. */
  const traced = (event: Event): Session | null => {
    const current = session;
    if (!current || !(event.target instanceof Node) || !current.root.contains(event.target)) return null;
    return current;
  };

  const onCompositionStart = (event: CompositionEvent) => {
    settle();
    const root = editingHost(event.target);
    if (!root) return;
    const observer = new MutationObserver((mutations) => {
      if (session !== current) return;
      for (const mutation of mutations) recordMutation(current, mutation);
    });
    const current: Session = { root, observer, marked: null, sent: 0, dropped: 0, tail: null };
    session = current;
    observer.observe(root, {
      subtree: true,
      childList: true,
      characterData: true,
      characterDataOldValue: true,
      attributes: true,
    });
    noteMarked(current);
    record(current, compositionBody(event, doc, current));
  };

  const onCompositionUpdate = (event: CompositionEvent) => {
    const current = traced(event);
    if (!current) return;
    noteMarked(current);
    takeMutations(current);
    record(current, compositionBody(event, doc, current));
  };

  // The marked text is not noted at the end: the node it was last seen in
  // while composing is the one `settled` reports on.
  const onCompositionEnd = (event: CompositionEvent) => {
    const current = traced(event);
    if (!current) return;
    takeMutations(current);
    record(current, compositionBody(event, doc, current));
    if (current.tail !== null) clearTimeout(current.tail);
    current.tail = setTimeout(settle, TAIL_MS);
  };

  const onInput = (event: Event) => {
    const current = traced(event);
    if (!current || !(event instanceof InputEvent)) return;
    // Noted before the changes are taken, so the text node the input method
    // just put the marked text in is marked in the change that added it.
    if (event.isComposing) noteMarked(current);
    takeMutations(current);
    record(current, {
      event: event.type === "input" ? "input" : "beforeinput",
      input: event.inputType,
      data: event.data === null ? null : event.data.length,
      composing: event.isComposing,
      caret: caretOf(doc, current.root, current.marked),
    });
  };

  // Capture on the document: each event is recorded before the editor's own
  // handlers change anything for it.
  doc.addEventListener("compositionstart", onCompositionStart, true);
  doc.addEventListener("compositionupdate", onCompositionUpdate, true);
  doc.addEventListener("compositionend", onCompositionEnd, true);
  doc.addEventListener("beforeinput", onInput, true);
  doc.addEventListener("input", onInput, true);
  return () => {
    doc.removeEventListener("compositionstart", onCompositionStart, true);
    doc.removeEventListener("compositionupdate", onCompositionUpdate, true);
    doc.removeEventListener("compositionend", onCompositionEnd, true);
    doc.removeEventListener("beforeinput", onInput, true);
    doc.removeEventListener("input", onInput, true);
    settle();
    flush();
  };
}

/** In Lattice Beta, trace this page's editors for the host's log; elsewhere nothing. */
export function installImeTrace(): () => void {
  const bridge: LatticeHost | undefined = window.latticeHost;
  if (window.__latticeImeTrace !== true || !bridge) return () => {};
  return traceCompositions(document, (records) => bridge.post("island:ime-trace", { records }));
}

function compositionBody(event: CompositionEvent, doc: Document, current: Session): Body {
  const type = event.type as "compositionstart" | "compositionupdate" | "compositionend";
  return { event: type, data: event.data?.length ?? 0, caret: caretOf(doc, current.root, current.marked) };
}

/**
 * The editor `target` is in: the outermost of its editable ancestors, short of
 * a `contenteditable="false"` one, which begins another editing context.
 */
function editingHost(target: EventTarget | null): Element | null {
  let host: Element | null = null;
  let element = target instanceof Element ? target : target instanceof Node ? target.parentElement : null;
  for (; element; element = element.parentElement) {
    const editable = element.getAttribute("contenteditable");
    if (editable === "false") break;
    if (editable !== null) host = element;
  }
  return host;
}

function kindOf(node: Node, marked: Text | null): NodeKind {
  const kind: NodeKind = { node: node.nodeName.toLowerCase() };
  if (node instanceof Element) {
    const classes = [...node.classList].slice(0, MAX_LISTED);
    if (classes.length > 0) kind.classes = classes;
    if (node.getAttribute("contenteditable") === "false") kind.uneditable = true;
  } else if (node instanceof CharacterData) {
    kind.length = node.length;
  }
  if (marked && (node === marked || node.contains(marked))) kind.composing = true;
  return kind;
}

/** How many levels under `root` `node` is; null once it is out of `root`. */
function depthOf(node: Node, root: Element): number | null {
  let depth = 0;
  for (let at: Node | null = node; at; at = at.parentNode) {
    if (at === root) return depth;
    depth += 1;
  }
  return null;
}

function caretOf(doc: Document, root: Element, marked: Text | null): Caret | null {
  const selection = doc.getSelection();
  const anchor = selection?.anchorNode;
  if (!selection || !anchor || !root.contains(anchor)) return null;
  try {
    const before = doc.createRange();
    before.setStart(root, 0);
    before.setEnd(anchor, selection.anchorOffset);
    // Only its length leaves this function.
    const position = before.toString().length;
    return { node: kindOf(anchor, marked), offset: selection.anchorOffset, position };
  } catch {
    return null;
  }
}
