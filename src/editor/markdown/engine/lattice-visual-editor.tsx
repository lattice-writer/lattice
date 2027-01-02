/**
 * The visual Markdown editor on Lattice's own engine: Tiptap for editing, the
 * round-trip core (markdown-document.ts) for reading and writing Markdown.
 * The canvas mounts it through the host contract in visual-editor-props.ts.
 *
 * Publication follows the contract the canvas already uses: a debounced
 * compare-and-swap `onChangeMarkdown(next, expected)`, a synchronous flush the
 * host calls before it hands the document elsewhere, history owned by the
 * host, and canonical text from the host applied without an undo step.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { useEffect, useLayoutEffect, useMemo, useRef, useState, type JSX } from "react";
import { useLingui } from "@lingui/react/macro";
import type { EditorOptions } from "@tiptap/core";
import { EditorContent, useEditor, useEditorState, type Editor } from "@tiptap/react";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { InlineMessage } from "../../../components/ui/inline-message";
import { notifyError } from "../../../telemetry/app-notify";
import { dismissAppToastByDedupeKey } from "../../../telemetry/app-log-store";
import { rebaseMarkdownDraft } from "../markdown-collab";
import { openMarkdownLink } from "../markdown-link-routing";
import { markdownPreviewSyncPolicy } from "../markdown-preview-sync-policy";
import { ProjectImageHostProvider } from "../project-image-host";
import { DocumentHeadingRail } from "../document-heading-rail";
import type { VisualMarkdownEditorProps } from "../visual-editor-props";
import { scrollToTarget } from "./block-window";
import { REFRESH_ANCHORS, plannedHeadings } from "./heading-anchors";
import { NO_HEADINGS, railHeadings, sameHeadings } from "./rail-headings";
import { PassiveView, passiveFor, revealPassiveLine } from "./passive-view";
import type { ImeGuard } from "./engine-keymap";
import { MathMacrosContext } from "./engine-node-views";
import { editorExtensions, readingExtensions } from "./editor-extensions";
import { useRawBlockLabels } from "./raw-block-labels";
import { attachHost, hostHistory, hostOf } from "./host-history";
import { adoptNodes, openMarkdown, serializeMarkdown, type MarkdownBaseline } from "./markdown-document";
import { openOptions } from "./open-options";
import { textWithoutAnchors } from "./paper-copy";
import { initialDocument, rebindBaseline } from "./initial-document";
import { SourceMap } from "./source-map";
import { selectionMarkdown } from "./selection-markdown";
import { buildLocalOverlays, buildOverlays, setOverlays } from "./source-overlays";
import { landOn, revealTarget } from "./reveal-target";
import { TableControls } from "./views/table-controls";
import { EngineChrome, EngineFindBar, createChrome } from "./chrome/engine-chrome";
import { watchPointerHold, type PointerHold } from "../../../lib/pointer-hold";
import { CANONICAL } from "./canonical-meta";
import { caretRowColumn } from "./draft-caret";
import { draftHost } from "./draft-host";
import { draftLockExtension } from "./draft-lock";
import type { DraftPoint } from "./draft-publication";
import { replaceDocument } from "./replace-document";
import "./lattice-visual-editor.css";
import "./lattice-visual-blocks.css";
import "./fitted-page.css";
import "./lattice-visual-chrome.css";
import { Annotatable } from "./views/annotate-button";

const EMPTY_MACROS: Record<string, string> = {};

/**
 * Everything the editor tracks outside React state, in one object the
 * extensions, effects and event handlers share. Mutated only outside render.
 */
type Host = {
  props: VisualMarkdownEditorProps;
  editor: Editor | null;
  composing: boolean;
  /** The file shown; empty before the first load. */
  path: string;
  /** Nothing has been loaded yet: the first document was deferred to a load (a long one). */
  fresh: boolean;
  /** The last Markdown the host accepted (or supplied) for `path`. */
  accepted: string;
  /** Block baseline of `accepted`; null when the engine declined the file. */
  baseline: MarkdownBaseline | null;
  /** The publisher bound to `path`, kept so a path switch still publishes to the old file. */
  publish: (next: string, expected: string) => boolean;
  /** The running draft's writing point; null outside one. */
  draft: DraftPoint | null;
  /** An edit is waiting for its debounced publication. */
  dirty: boolean;
  /** A publication the host rejected, kept until canonical text arrives to rebase onto. */
  rejected: string | null;
  idleTimer: ReturnType<typeof setTimeout> | null;
  maxTimer: ReturnType<typeof setTimeout> | null;
  setReason: (reason: string | null) => void;
  setBusy: (busy: boolean) => void;
  /** Localized notification copy, refreshed every render. */
  messages: HostMessages | null;
  /** The Enter that commits an IME candidate is swallowed until this time. */
  ime: ImeGuard;
  /** Bumped by every scheduled load; a load that is no longer the latest does nothing. */
  loadGeneration: number;
  /** The kind of load waiting for its microtask, if any. */
  pending: "swap" | "canonical" | null;
  /** The source map of the last document and baseline it was asked for. */
  map: SourceMap | null;
  /** What the host was last told of the caret and the selection, so it hears only changes. */
  reported: { caret: string | null; selection: string | null };
  /** Clears the mark the last jump left. */
  revealTimer: ReturnType<typeof setTimeout> | null;
  /** A press held in the document: a selection being dragged out is reported when it ends. */
  pointerHold: PointerHold | null;
};

/**
 * The source map for the document as shown against the accepted Markdown
 * (R-SRC-1). Rebuilt only for a new document or baseline; the blocks'
 * placement is shared per baseline, so a rebuild costs one pass over the
 * top-level nodes.
 */
function sourceMapOf(host: Host): SourceMap | null {
  const { editor, baseline } = host;
  if (!editor || editor.isDestroyed || !baseline) return null;
  const { doc } = editor.state;
  if (host.map?.doc !== doc || host.map.baseline !== baseline) host.map = new SourceMap(doc, baseline, host.accepted);
  return host.map;
}

/** Repaint what is placed from source coordinates: carets, comments, changes, labels (R-SRC-2–11). */
function refreshOverlays(host: Host) {
  const { editor, props } = host;
  if (!editor || editor.isDestroyed) return;
  const inputs = {
    cursors: props.presenceCursors ?? [],
    comments: props.editorComments ?? [],
    frontMatter: props.frontMatter ?? "",
    activeComment: props.activeEditorCommentId ?? null,
    changes: props.overleafChanges ?? [],
    labels: Boolean(props.synchronizeSourceScroll),
  };
  const local = props.localReview?.changes.length ? props.localReview : null;
  const empty = !inputs.cursors.length && !inputs.comments.length && !inputs.changes.length && !inputs.labels && !local;
  if (empty && !editor.view.dom.querySelector("[data-source-line], [data-lx-comment], [data-lx-comment-block], [data-lx-change], .lx-md-peer-caret")) return;
  const map = empty ? null : sourceMapOf(host);
  editor.view.dispatch(setOverlays(editor.state.tr, buildOverlays(editor.state.doc, map, inputs), buildLocalOverlays(editor.state.doc, map, local)));
}

/**
 * Tell the host where the caret is in Markdown (row, column), and what the
 * selection is as Markdown (R-SRC-1, R-SRC-12). The caret is reported only
 * while the document matches the accepted Markdown, so a pending edit never
 * reports coordinates in text the host has not seen yet; it follows once the
 * edit is published.
 */
function reportSelection(host: Host) {
  const { editor, props } = host;
  if (!editor || editor.isDestroyed) return;
  const { selection } = editor.state;
  if (props.onCaretChange && !host.dirty) {
    const map = sourceMapOf(host);
    const caret = map && caretRowColumn(editor.state.doc, map, selection.head);
    const key = caret ? caret.join(":") : "";
    if (caret && key !== host.reported.caret) {
      host.reported.caret = key;
      props.onCaretChange(caret[0], caret[1]);
    }
  }
  if (props.onSelectionMarkdown) {
    const value = selectionMarkdown(editor.state, () => sourceMapOf(host));
    if (value !== host.reported.selection) {
      host.reported.selection = value;
      props.onSelectionMarkdown(value);
    }
  }
}

type HostMessages = { unavailable: string; source: string; title: string; detail: string; copy: string; restore: string };

function clearTimers(host: Host) {
  if (host.idleTimer) clearTimeout(host.idleTimer);
  if (host.maxTimer) clearTimeout(host.maxTimer);
  host.idleTimer = null;
  host.maxTimer = null;
}

/** How long a jump waits for the document it names to be the one shown before giving up. */
const REVEAL_WAIT_MS = 3000;

/**
 * Serialize and publish a pending edit. Returns whether the document is safe to
 * hand to another owner: false while an IME composition is open, and once when
 * the host rejects the publication (the draft is kept for rebasing).
 */
function publishPending(host: Host, allowDuringComposition = false): boolean {
  clearTimers(host);
  const { editor } = host;
  if (!host.dirty || !editor || editor.isDestroyed || !host.baseline) return true;
  if (host.composing && !allowDuringComposition) return false;
  if (host.draft) return draftSide.publish(host);
  host.dirty = false;
  let result: ReturnType<typeof serializeMarkdown>;
  try {
    result = serializeMarkdown(editor.state.doc, host.baseline);
  } catch (error) {
    // A document the serializer refuses (malformed table spans, R-FMT-11) is never written.
    console.warn("[lattice-visual-editor] not publishing an unwritable document", error);
    return true;
  }
  if (result.text === host.accepted) {
    // A new empty line writes nothing, but the caret moved onto it, and its block still maps.
    host.baseline = adoptNodes(result.baseline, editor.state.doc);
    reportSelection(host);
    return true;
  }
  if (host.publish(result.text, host.accepted)) {
    host.accepted = result.text;
    host.baseline = adoptNodes(result.baseline, editor.state.doc);
    host.rejected = null;
    // Carets and overlays follow the Markdown the host now has.
    refreshOverlays(host);
    reportSelection(host);
    return true;
  }
  host.rejected = result.text;
  return false;
}

/** The draft's side of the editor (draft-host.ts). */
const draftSide = draftHost<Host>({
  load: (host, text) => loadDocument(host, text),
  sourceMap: (host) => sourceMapOf(host),
  flush: (host) => publishPending(host, true),
  published: (host) => {
    refreshOverlays(host);
    reportSelection(host);
  },
});

function schedulePublication(host: Host) {
  host.dirty = true;
  const policy = markdownPreviewSyncPolicy(host.accepted.length);
  if (host.idleTimer) clearTimeout(host.idleTimer);
  host.idleTimer = setTimeout(() => publishPending(host), policy.publicationIdleMs);
  host.maxTimer ??= setTimeout(() => publishPending(host), policy.publicationMaxMs);
}

/** Show `text` and make it the accepted Markdown. `draft`, when given, is shown instead as an unpublished edit. */
function loadDocument(host: Host, text: string, draft?: string, otherFile = false) {
  const { editor } = host;
  if (!editor || editor.isDestroyed) return;
  clearTimers(host);
  const fresh = host.fresh;
  host.fresh = false;
  host.accepted = text;
  host.dirty = false;
  host.rejected = null;
  host.reported = { caret: null, selection: null };
  const options = openOptions(host.props);
  const opened = openMarkdown(text, editor.schema, options);
  if ("unavailable" in opened) {
    host.baseline = null;
    // Still show what can be shown, read-only: a file with mixed line endings
    // reads fine once normalized, but it must never be written back that way.
    const shown = openMarkdown(text.replace(/\r\n?/g, "\n"), editor.schema, options);
    if ("unavailable" in shown) editor.commands.clearContent(false);
    else replaceDocument(editor, shown.doc, fresh, otherFile);
    host.setReason(host.messages?.unavailable ?? "");
    return;
  }
  host.baseline = opened.baseline;
  const restored = draft == null ? null : openMarkdown(draft, editor.schema, options);
  if (restored && !("unavailable" in restored)) {
    replaceDocument(editor, restored.doc, fresh, otherFile);
    schedulePublication(host);
  } else {
    replaceDocument(editor, opened.doc, fresh, otherFile);
  }
  host.baseline = adoptNodes(opened.baseline, editor.state.doc);
  host.setReason(null);
  refreshOverlays(host);
  reportSelection(host);
  if (host.draft && host.props.draft) draftSide.place(host, host.props.draft.at);
}

/**
 * Canonical text arrived for the shown file. A pending or rejected local edit
 * is rebased onto it when the two touch different text; otherwise the
 * canonical text wins and the draft is offered back to the user.
 */
function reconcileCanonical(host: Host, text: string) {
  const { editor } = host;
  if (!editor || text === host.accepted) return;
  if (host.draft) return draftSide.reconcile(host, text);
  let draft = host.rejected;
  if (host.dirty && host.baseline) {
    try {
      draft = serializeMarkdown(editor.state.doc, host.baseline).text;
    } catch {
      draft = null;
    }
  }
  if (draft == null || draft === host.accepted || draft === text) {
    loadDocument(host, text);
    return;
  }
  const rebased = rebaseMarkdownDraft(host.accepted, draft, text);
  if (rebased != null && host.publish(rebased, text)) {
    loadDocument(host, rebased);
    return;
  }
  loadDocument(host, text);
  notifyConflict(host, draft);
}

/**
 * Apply the host's current file and text on a microtask: outside React's
 * commit, so node views mount without lifecycle warnings (R-PUB-10). A swap
 * keeps the view busy and read-only until the new file is shown (R-PUB-8);
 * a later schedule supersedes an earlier one, so switching back before a swap
 * lands keeps the retained document (R-PUB-9).
 */
function scheduleLoad(host: Host, kind: "swap" | "canonical") {
  const generation = ++host.loadGeneration;
  host.pending = kind;
  if (kind === "swap") {
    host.setBusy(true);
    host.editor?.setEditable(false, false);
  }
  queueMicrotask(() => {
    if (generation !== host.loadGeneration) return;
    host.pending = null;
    const { editor } = host;
    if (!editor || editor.isDestroyed) return;
    const text = host.props.text;
    if (kind === "swap") {
      loadDocument(host, text, undefined, true);
      host.setBusy(false);
      const canEdit = (host.props.editable ?? true) && host.baseline != null;
      if (editor.isEditable !== canEdit) editor.setEditable(canEdit, false);
    } else if (!host.composing) {
      reconcileCanonical(host, text);
    }
  });
}

function notifyConflict(host: Host, draft: string) {
  const messages = host.messages;
  if (!messages) return;
  const key = `lattice-visual-conflict:${host.path}`;
  const path = host.path;
  const dismiss = () => dismissAppToastByDedupeKey(key);
  notifyError(messages.source, messages.title, {
    detail: messages.detail,
    timeoutMs: 0,
    dedupeKey: key,
    // Copying keeps the toast: Restore is still to be decided.
    primaryAction: { label: messages.copy, onClick: () => writeText(draft), keepOpen: true },
    secondaryAction: {
      label: messages.restore,
      onClick: () => {
        if (host.path === path) loadDocument(host, host.accepted, draft);
        dismiss();
      },
    },
    onDismiss: dismiss,
  });
}

/** ProseMirror props for the writing surface: its accessible role, and link opening. */
function surfaceProps(label: string): EditorOptions["editorProps"] {
  return {
    attributes: { class: "lx-md-surface", role: "textbox", "aria-multiline": "true", "aria-label": label },
    // "" hands the copy on to Tiptap's own text serializer.
    clipboardTextSerializer: (_slice, view) => {
      const host = hostOf<Host>((view.dom as HTMLElement & { editor?: Editor }).editor);
      return host && openOptions(host.props).paperSpans ? textWithoutAnchors(view) : "";
    },
    handleDOMEvents: {
      // A click on a link follows it (R-INL-3); Shift- or Alt-click, or a
      // drag that selected text, stays with the selection. A wiki link keeps
      // its text editable, so only Mod-click (or any click while read-only)
      // opens its page (R-INL-6). Handled on the DOM click, not ProseMirror's
      // position-mapped click, so it never depends on layout.
      click: (view, event) => {
        const host = hostOf<Host>((view.dom as HTMLElement & { editor?: Editor }).editor);
        if (!host || event.shiftKey || event.altKey || window.getSelection()?.isCollapsed === false) return false;
        const target = event.target as HTMLElement | null;
        const wiki = target?.closest?.("[data-lattice-wiki]");
        if (wiki) {
          if (!(event.metaKey || event.ctrlKey || !view.editable)) return false;
          // A wiki link opens its page by document name; the heading slug stays for the page to use.
          const name = (wiki.getAttribute("data-target") ?? "").split("#")[0]!;
          const doc = host.props.workspaceIndex?.getDoc(name);
          if (doc) host.props.onOpenProjectPath?.(doc.path);
          event.preventDefault();
          return true;
        }
        const anchor = target?.closest?.("a[href]");
        if (!anchor) return false;
        event.preventDefault();
        openMarkdownLink(host.props.activePath, anchor.getAttribute("href") ?? "", host.props.onOpenProjectPath, view.dom);
        return true;
      },
      // IME: never publish or hand the document away mid-composition, and apply
      // canonical text that arrived during it once the composition ends.
      compositionstart: (view) => {
        const host = hostOf<Host>((view.dom as HTMLElement & { editor?: Editor }).editor);
        if (host) host.composing = true;
        return false;
      },
      compositionend: (view) => {
        const host = hostOf<Host>((view.dom as HTMLElement & { editor?: Editor }).editor);
        // The committing Enter can follow in the same turn (WebKit); the keymap swallows it.
        if (host) host.ime.composingUntil = performance.now() + 50;
        // WebKit can deliver the committing transaction right after compositionend.
        queueMicrotask(() => {
          if (!host) return;
          host.composing = false;
          if (host.props.activePath === host.path) reconcileCanonical(host, host.props.text);
          if (host.dirty) schedulePublication(host);
        });
        return false;
      },
    },
  };
}

/**
 * The editor once its ProseMirror view is mounted, else null. Tiptap creates
 * the editor before `EditorContent` mounts the view, and every view access
 * before that throws; effects here wait for this instead.
 */
function useMountedEditor(editor: Editor | null): Editor | null {
  const [mounted, setMounted] = useState<Editor | null>(null);
  useEffect(() => {
    if (!editor) return;
    const update = () => setMounted(isMounted(editor) ? editor : null);
    update();
    editor.on("mount", update);
    editor.on("unmount", update);
    return () => {
      editor.off("mount", update);
      editor.off("unmount", update);
    };
  }, [editor]);
  return mounted;
}

const isMounted = (editor: Editor) => !editor.isDestroyed && Boolean((editor as unknown as { editorView?: unknown }).editorView);

export function LatticeVisualMarkdownEditor(props: VisualMarkdownEditorProps): JSX.Element {
  const { text, activePath, editable = true, optimizeForReading, onEligibilityChange, onFlushPendingChange } = props;
  const { t } = useLingui();
  const labels = useRawBlockLabels();
  const unavailableMessage = t`Visual editing is unavailable because this Markdown contains unsupported or lossy syntax. Use source mode to preserve it.`;
  const [initial] = useState(() => initialDocument(props));
  const [reason, setReason] = useState<string | null>(initial.unavailable ? unavailableMessage : null);
  const [busy, setBusy] = useState(false);
  const [layer, setLayer] = useState<HTMLDivElement | null>(null);
  const [ime] = useState<ImeGuard>(() => ({ composingUntil: 0 }));
  const host = useRef<Host>({
    props,
    editor: null,
    composing: false,
    // A deferred first document loads through the swap the first effect schedules.
    path: initial.deferred ? "" : activePath,
    fresh: Boolean(initial.deferred),
    accepted: text,
    baseline: initial.baseline,
    publish: props.onChangeMarkdown,
    draft: null,
    dirty: false,
    rejected: null,
    idleTimer: null,
    maxTimer: null,
    setReason,
    setBusy,
    messages: null,
    ime,
    loadGeneration: 0,
    pending: null,
    map: null,
    reported: { caret: "", selection: "" },
    revealTimer: null,
    pointerHold: null,
  });
  const [chrome] = useState(() => createChrome(props));
  // Extensions are read once, when the editor is created; labels are fixed then.
  const [extensions] = useState(() => editorExtensions(labels, ime, chrome, hostHistory(publishPending), draftLockExtension({
    refused: (editor, kind) => hostOf<Host>(editor)?.props.draft?.onRefused(kind),
    paste: (editor, pasted) => {
      const served = hostOf<Host>(editor);
      if (served) draftSide.paste(served, pasted);
    },
    enter: (editor, paragraph) => {
      const served = hostOf<Host>(editor);
      if (served) draftSide.enter(served, paragraph);
    },
    unwritten: (editor, doc) => {
      const served = hostOf<Host>(editor);
      return Boolean(served && draftSide.unwritten(served, doc));
    },
  })));
  const [reading] = useState(() => () => readingExtensions(labels, ime));

  // A large read-only document opens passive until the reader asks for the complete editor (R-PERF-1–3).
  const [activated, setActivated] = useState<{ path: string; href: string | null } | null>(null);
  // The passive view draws no overlays, and a tracked change must not go unmarked.
  const passiveWanted = !editable && activated?.path !== activePath && !props.localReview?.changes.length;
  // Only these shape the passive layout.
  const passive = useMemo(
    () => (passiveWanted ? passiveFor(text, activePath, optimizeForReading, props.textColors) : null),
    [passiveWanted, text, activePath, optimizeForReading, props.textColors],
  );

  useLayoutEffect(() => {
    const current = host.current;
    current.props = props;
    chrome.host.setProps(props);
    current.messages = {
      unavailable: unavailableMessage,
      source: t`Preview`,
      title: t`This document changed in the same place`,
      detail: t`The shared version is shown. Your visual draft was kept — copy it, or restore it and try again.`,
      copy: t`Copy draft`,
      restore: t`Restore draft and retry`,
    };
    // A path switch keeps the old publisher until the old file's edit is out.
    if (props.activePath === current.path) current.publish = props.onChangeMarkdown;
  });

  const [editorProps] = useState(() => surfaceProps(t`Markdown document editor`));
  const instance = useEditor({
    extensions,
    content: initial.content,
    // Kept in step with the effect below: Tiptap re-applies these options on re-render.
    editable: editable && reason == null,
    immediatelyRender: true,
    shouldRerenderOnTransaction: false,
    editorProps,
    onTransaction: ({ transaction }) => {
      if (transaction.docChanged && !transaction.getMeta(CANONICAL) && host.current.baseline) schedulePublication(host.current);
      if ((transaction.selectionSet || transaction.docChanged) && !host.current.pointerHold?.held()) reportSelection(host.current);
    },
  }, []);
  const editor = useMountedEditor(instance);

  // Each report re-renders App, and a drag past the edge changes the selection
  // every autoscroll step (#777): a dragged selection is reported once, on release.
  useEffect(() => {
    if (!editor || editor.isDestroyed) return;
    const current = host.current;
    const hold = watchPointerHold(editor.view.dom, () => reportSelection(current));
    current.pointerHold = hold;
    return () => {
      hold.dispose();
      if (current.pointerHold === hold) current.pointerHold = null;
    };
  }, [editor]);

  // The section rail (R-BLK-13): the document's headings, less a generated paper Contents (R-BLK-14).
  const railItems = useEditorState({
    editor: instance,
    selector: ({ editor: current }) => (current ? railHeadings(plannedHeadings(current.state), current.state.doc.content.size) : NO_HEADINGS),
    equalityFn: sameHeadings,
  }) ?? NO_HEADINGS;
  useEffect(() => {
    if (editor && !editor.isDestroyed) editor.view.dispatch(editor.state.tr.setMeta(REFRESH_ANCHORS, true).setMeta("addToHistory", false));
  }, [editor, optimizeForReading]);

  // Load the active file, and reconcile canonical text from the host: our
  // own echo is ignored, anything else replaces the document.
  useEffect(() => {
    const current = host.current;
    current.editor = editor;
    if (!editor || editor.isDestroyed) return;
    attachHost(editor, current, publishPending);
    if (current.baseline) current.baseline = rebindBaseline(current.baseline, editor);
    if (current.path !== activePath) {
      // Publish the previous file's pending edit through the previous file's publisher.
      if (current.path) publishPending(current, true);
      current.path = activePath;
      current.publish = current.props.onChangeMarkdown;
      scheduleLoad(current, "swap");
      return;
    }
    // A pending swap reads the latest text when it lands.
    if (current.pending !== "swap" && (text !== current.accepted || current.pending)) scheduleLoad(current, "canonical");
  }, [activePath, editor, text]);

  // After the load effect, so a start reads the file just shown.
  const drafting = Boolean(props.draft);
  useEffect(() => {
    queueMicrotask(() => draftSide.sync(host.current));
  }, [activePath, drafting, editor]);

  useEffect(() => {
    onEligibilityChange?.(reason);
  }, [onEligibilityChange, reason]);

  // A link into the paper followed from the passive view lands once the complete editor shows (R-PERF-2).
  useEffect(() => {
    const href = activated?.href;
    if (!href || passive || !editor || editor.isDestroyed) return;
    const frame = requestAnimationFrame(() => {
      openMarkdownLink(host.current.props.activePath, href, host.current.props.onOpenProjectPath, editor.view.dom);
    });
    return () => cancelAnimationFrame(frame);
  }, [activated, editor, passive]);

  // A jump lands once the document it names is the one shown: after a file
  // swap's load, and on text the host has accepted (so its lines are the
  // host's). It is answered either way, landed or given up on.
  const { revealRequest } = props;
  useEffect(() => {
    if (!revealRequest) return;
    const deadline = performance.now() + REVEAL_WAIT_MS;
    let frame = 0;
    const attempt = () => {
      const current = host.current;
      const shown = current.path === activePath && current.pending == null && current.accepted === current.props.text;
      const landed = passive && "line" in revealRequest.target
        ? revealPassiveLine(layer, passive, revealRequest.target.line)
        : shown && revealTarget(current, sourceMapOf(current), revealRequest.target);
      if (!landed && performance.now() < deadline) {
        frame = requestAnimationFrame(attempt);
        return;
      }
      current.props.onRevealHandled?.(revealRequest.id);
    };
    frame = requestAnimationFrame(attempt);
    return () => cancelAnimationFrame(frame);
  }, [activePath, editor, layer, passive, revealRequest]);

  // The chrome reads the source map through the host; a settled read publishes a pending edit first.
  useEffect(() => {
    chrome.host.setSourceMap((settle) => {
      if (settle) publishPending(host.current);
      return sourceMapOf(host.current);
    });
  }, [chrome]);

  // New carets, comments or changes from the host repaint, outside React's commit.
  const { presenceCursors, editorComments, frontMatter, activeEditorCommentId, overleafChanges, localReview, synchronizeSourceScroll } = props;
  useEffect(() => {
    if (!editor) return;
    let live = true;
    queueMicrotask(() => {
      if (live) refreshOverlays(host.current);
    });
    return () => {
      live = false;
    };
  }, [activeEditorCommentId, editor, editorComments, frontMatter, localReview, overleafChanges, presenceCursors, synchronizeSourceScroll]);

  useEffect(() => {
    if (!editor || editor.isDestroyed) return;
    const canEdit = editable && reason == null;
    if (editor.isEditable !== canEdit) editor.setEditable(canEdit, false);
  }, [editable, editor, reason]);

  useLayoutEffect(() => {
    if (!onFlushPendingChange) return;
    onFlushPendingChange(() => publishPending(host.current));
    return () => onFlushPendingChange(null);
  }, [onFlushPendingChange]);

  // Unmounting (a mode or tab switch) publishes the final edit while the editor is alive.
  useLayoutEffect(() => () => {
    publishPending(host.current, true);
    clearTimers(host.current);
    if (host.current.revealTimer) clearTimeout(host.current.revealTimer);
  }, []);

  return (
    <MathMacrosContext.Provider value={props.macros ?? EMPTY_MACROS}>
      <ProjectImageHostProvider activePath={activePath} loadAsset={props.onLoadAsset} revision={props.assetRevision}>
        <div ref={setLayer} className={`lx-md-editor${optimizeForReading ? " is-reading" : ""}`} aria-busy={busy || undefined}>
          {reason && !onEligibilityChange && (
            <InlineMessage level="warning" className="lx-md-eligibility">{reason}</InlineMessage>
          )}
          {passive ? (
            <PassiveView model={passive} props={props} reading={reading} onActivate={(href) => setActivated({ path: activePath, href })} />
          ) : (
            <>
              <DocumentHeadingRail
                items={railItems}
                onSelect={(item) => {
                  const find = () => layer?.querySelector<HTMLElement>(`[id="${CSS.escape(item.id)}"]`);
                  const heading = find();
                  if (!heading || !editor || editor.isDestroyed) return;
                  // A heading still standing in as a placeholder is drawn first,
                  // then landed on like any jump, in the heading now drawn.
                  scrollToTarget(heading, { block: "center" });
                  const drawn = find() ?? heading;
                  if (!drawn.isConnected) return;
                  const pos = editor.view.posAtDOM(drawn, 0);
                  landOn(host.current, { from: pos, to: pos });
                }}
              />
              {/* Before the article, so the sticky find bar stays in view over its whole length. */}
              {editor && <EngineFindBar editor={editor} chrome={chrome} />}
              <Annotatable.Provider value={props.onCreateComment ? (props.annotationComposer ? "annotate" : "comment") : null}>
                <EditorContent editor={instance} />
              </Annotatable.Provider>
              {editor && <TableControls editor={editor} layer={layer} paperMode={openOptions(props).paperSpans ?? false} />}
              {editor && <EngineChrome editor={editor} chrome={chrome} layer={layer} />}
            </>
          )}
        </div>
      </ProjectImageHostProvider>
    </MathMacrosContext.Provider>
  );
}
