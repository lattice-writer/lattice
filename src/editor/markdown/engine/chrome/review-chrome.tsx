/**
 * Review in the visual engine (spec R-SRC-5–9):
 *
 * - A tracked change offers "Suggested change" with its author and Accept or
 *   Reject. Opened by hovering, it survives the pointer crossing the gap to
 *   it; opened with Enter, it takes focus and gives it back on Escape. One of
 *   the writer's own marked on a whole block shows its lines before and after,
 *   and a click on its label keeps the popover open.
 * - "Comment" opens "Add comment" for the selection, which stays marked while
 *   the comment is written and follows edits made meanwhile. The comment is
 *   anchored in Markdown offsets; a selection with no exact place, or whose
 *   text changed, is refused with a message. Escape or a click outside
 *   closes it like a popover; words already written are kept and come back
 *   when the same passage is commented on again. Cancel discards them.
 * - Where the host writes notes with the source's note form
 *   (`annotationComposer`), the same request opens that form instead: the
 *   quote with where it is, the intent chips, Save and Save and revise now.
 *   A note may carry an intent alone, and the intent is kept with the words.
 *   The host's own Annotate selection opens it on the selection too.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
/* eslint-disable react-refresh/only-export-components -- the Comment request and the composer it opens belong together */
import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties } from "react";
import { createPortal } from "react-dom";
import { useLingui } from "@lingui/react/macro";
import type { Editor } from "@tiptap/core";
import { AllSelection, NodeSelection, TextSelection } from "@tiptap/pm/state";
import type { TrackedChange } from "../../../../overleaf/use-overleaf-realtime";
import { BlockSelection } from "../block-selection";
import { Button } from "../../../../components/ui/button";
import { Check, X } from "lucide-react";
import { formatCommentTimestamp } from "../../../comments/editor-comments";
import { changeDot, changeWords } from "../../../tracked-changes";
import { Textarea } from "../../../../components/ui/textarea";
import { AnnotationForm } from "../../../comments/annotation-form";
import { blockName } from "../../../comments/block-name";
import type { AnnotationIntent, NoteProgress } from "../../../comments/editor-comment-data";
import { commentDraft, setCommentDraft } from "../source-overlays";
import { drawnBlock, drawnBox } from "../block-notes";
import { partOffsets } from "../formula-part/part-offsets";
import type { PartSelection } from "../formula-part/part-selection";
import type { Node as ProseMirrorNode } from "@tiptap/pm/model";
import { onAnnotateAsked } from "../views/annotate-button";
import { useChromeRequest, type ChromeHost } from "./chrome-host";
import type { SourceMap } from "../source-map";
import { popupMotionClassName } from "../../../../components/ui/popup-motion";
import { markOf, place, useCloseOffTheWay } from "./popover";
import { notifyError } from "../../../../telemetry/app-notify";
import { useDismissOnOutsidePointer } from "../../../../hooks/use-dismiss-on-outside-pointer";
import { drafting } from "../draft-lock";
import { beforeAndAfter, parseLocalId, type LocalReview } from "../local-changes";
import { joinList } from "../../../../i18n";

/** Accept or Reject for the tracked change under the pointer, or focused and opened with Enter. */
export function ChangePopover({ editor, host }: { editor: Editor; host: ChromeHost }) {
  const { t } = useLingui();
  const [open, setOpen] = useState<{ id: string; mark: HTMLElement; keyboard: boolean; now: number } | null>(null);
  const [popover, setPopover] = useState<HTMLDivElement | null>(null);

  useEffect(() => {
    const surface = editor.view.dom;
    const hover = (event: MouseEvent) => {
      const mark = markOf(event.target, "data-lx-change");
      if (mark) setOpen((current) => (current?.keyboard ? current : { id: mark.dataset.lxChange!, mark, keyboard: false, now: Date.now() }));
    };
    const key = (event: KeyboardEvent) => {
      const mark = markOf(event.target, "data-lx-change");
      if (!mark || event.key !== "Enter") return;
      event.preventDefault();
      setOpen({ id: mark.dataset.lxChange!, mark, keyboard: true, now: Date.now() });
    };
    const click = (event: MouseEvent) => {
      const mark = markOf(event.target, "data-lx-change-block");
      if (mark) setOpen({ id: mark.dataset.lxChange!, mark, keyboard: true, now: Date.now() });
    };
    surface.addEventListener("mouseover", hover);
    surface.addEventListener("keydown", key);
    surface.addEventListener("click", click);
    return () => {
      surface.removeEventListener("mouseover", hover);
      surface.removeEventListener("keydown", key);
      surface.removeEventListener("click", click);
    };
  }, [editor]);

  useCloseOffTheWay(open && !open.keyboard ? popover : null, () => open?.mark.getBoundingClientRect() ?? null, () => setOpen(null));
  useDismissOnOutsidePointer(open?.keyboard ? popover : null, () => setOpen(null));

  const actions = host.props().overleafTrackChangeActions;
  // Always the latest suggestion with this id: canonical updates move and rewrite them.
  const change = open ? host.props().overleafChanges?.find((candidate) => candidate.id === open.id) ?? null : null;
  useLayoutEffect(() => {
    if (!popover || !open) return;
    place(popover, open.mark);
    if (open.keyboard) popover.querySelector("button")?.focus();
  }, [open, popover]);

  const local = open ? localShown(host, open.id, open.mark.hasAttribute("data-lx-change-block")) : null;
  if (open && local) {
    const decide = (accept: boolean) => {
      local.review.onDecide(local.version, local.indices, accept);
      setOpen(null);
      // ⌘Z belongs to the page's editor, which hands it to the host.
      editor.view.focus();
    };
    return createPortal(
      <div
        ref={setPopover}
        role="dialog"
        aria-label={t`Tracked change`}
        className={`lx-md-change-popover${local.block ? " is-block" : ""} ${popupMotionClassName}`}
        style={{ position: "fixed", left: 0, top: 0 }}
        onKeyDown={(event) => {
          if (event.key !== "Escape") return;
          event.preventDefault();
          setOpen(null);
          editor.view.focus();
        }}
      >
        <span className="lx-md-change-author">
          <span className="lx-md-change-dot" aria-hidden="true" />
          {local.author}
        </span>
        {local.block ? (
          <span className="lx-md-change-lines">
            {/* Lines added or removed whole have no other side to show. */}
            {local.before && <>
              <span className="lx-md-change-side">{t`Before`}</span>
              <span className="lx-md-change-source lx-change is-delete lx-change-start lx-change-end">{local.before}</span>
            </>}
            {local.after && <>
              <span className="lx-md-change-side">{t`After`}</span>
              <span className="lx-md-change-source lx-change is-insert lx-change-start lx-change-end">{local.after}</span>
            </>}
          </span>
        ) : (
          <span className="lx-change-drawn">
            {local.before && <span className="lx-change is-delete lx-change-start lx-change-end">{local.before}</span>}
            {local.before && local.after && " "}
            {local.after && <span className="lx-change is-insert lx-change-start lx-change-end">{local.after}</span>}
          </span>
        )}
        <span className="lx-md-change-actions">
          <Button variant="tinted" size="compact" onClick={() => decide(true)}><Check size={14} aria-hidden="true" />{t`Accept`}</Button>
          <Button variant="ghost" size="compact" disabled={drafting(editor.state)} onClick={() => decide(false)}><X size={14} aria-hidden="true" />{t`Reject`}</Button>
        </span>
      </div>,
      document.body,
    );
  }

  if (!open || !change || !actions) return null;
  const shown: TrackedChange = change;
  // The writer's own replacement is decided whole, so its card draws both halves.
  const other = change.own
    ? host.props().overleafChanges?.find((candidate) => candidate.own && candidate.position === change.position && candidate.deletion !== change.deletion)
    : undefined;
  const words = (deletion: boolean) => changeWords([change, other].find((half) => half?.deletion === deletion)?.text ?? "").words;
  const removed = words(true);
  const added = words(false);
  const close = (restoreFocus: boolean) => {
    setOpen(null);
    if (restoreFocus) (editor.view.dom.querySelector<HTMLElement>(`[data-lx-change="${CSS.escape(open.id)}"]`) ?? open.mark).focus();
  };
  const act = (run: (value: TrackedChange) => void) => {
    run(shown);
    close(open.keyboard);
  };
  return createPortal(
    <div
      ref={setPopover}
      role="dialog"
      aria-label={t`Suggested change`}
      className={`lx-md-change-popover ${popupMotionClassName}`}
      style={{ position: "fixed", left: 0, top: 0, "--lx-md-change-color": changeDot(change) } as CSSProperties}
      onKeyDown={(event) => {
        if (event.key !== "Escape") return;
        event.preventDefault();
        close(true);
      }}
    >
      <span className="lx-md-change-author">
        <span className="lx-md-change-dot" aria-hidden="true" />
        {actions.authorName(change.userId)}
        {change.timestamp && <span className="lx-md-change-time">{formatCommentTimestamp(change.timestamp, open.now)}</span>}
      </span>
      <span className="lx-change-drawn">
        {removed && <span className="lx-change is-delete">{removed}</span>}
        {removed && added && " "}
        {added && <span className="lx-change is-insert">{added}</span>}
      </span>
      {actions.canAct() && (
        <span className="lx-md-change-actions">
          <Button variant="tinted" size="compact" onClick={() => act(actions.onAccept)}><Check size={14} aria-hidden="true" />{t`Accept`}</Button>
          <Button variant="ghost" size="compact" disabled={drafting(editor.state)} onClick={() => act(actions.onReject)}><X size={14} aria-hidden="true" />{t`Reject`}</Button>
        </span>
      )}
    </div>,
    document.body,
  );
}

/** What the popover shows of the writer's own change `id`, while it is still the one the host has. */
function localShown(host: ChromeHost, id: string, block: boolean) {
  const parsed = parseLocalId(id);
  const review: LocalReview | undefined = host.props().localReview;
  if (!parsed || !review || parsed.version !== review.version) return null;
  const changes = parsed.indices.map((index) => review.changes[index]).filter((change) => change != null);
  if (changes.length !== parsed.indices.length) return null;
  const author = joinList([...new Set(changes.map((change) => change.author))]);
  const map = host.sourceMap(false);
  const words = changes[0]!;
  const lines = block && map
    ? beforeAndAfter(review.prefix + map.text, review.changes, parsed.indices)
    : { before: changeWords(words.removed).words, after: changeWords(words.added).words };
  return { review, ...parsed, author, block, ...lines };
}

/** Ask for a comment on the current selection (the toolbar's Comment). */
export function requestComment(host: ChromeHost) {
  host.ask({ kind: "comment" });
}

/**
 * The selection's text range: a node selection below the top level (a task
 * item's, between its siblings) has no text position of its own at its
 * edges, where the source map has no place, so its first and last text
 * positions inside the block are used instead, and so are those of several
 * blocks selected together, from the first's start to the last's end. A leaf
 * block (a display formula, a rule) has no text position inside it at all,
 * so its own from/to is kept, as it is whenever the search for one lands
 * outside the blocks (a near position can cross into a neighbour). A range or
 * All selection keeps its own `from`/`to`.
 */
export function selectionTextRange(editor: Editor): { from: number; to: number } {
  const { selection, doc } = editor.state;
  if (!(selection instanceof NodeSelection || selection instanceof BlockSelection)) return { from: selection.from, to: selection.to };
  const { from: nodeFrom, to: nodeTo } = selection;
  if (selection instanceof NodeSelection && selection.node.isLeaf) return { from: nodeFrom, to: nodeTo };
  const from = TextSelection.near(doc.resolve(Math.min(nodeFrom + 1, doc.content.size)), 1).from;
  const to = TextSelection.near(doc.resolve(Math.max(nodeTo - 1, 0)), -1).to;
  if (from < nodeFrom || from > nodeTo || to < nodeFrom || to > nodeTo) return { from: nodeFrom, to: nodeTo };
  return { from: Math.min(from, to), to: Math.max(from, to) };
}

/** The passage the composer is open on; `from` is its Markdown offset, null where it has no exact place. */
type Draft = { quote: string; whole: boolean; from: number | null };

/** Where the draft range sits in the Markdown, or why it cannot be placed. */
function anchorDraft(editor: Editor, host: ChromeHost, draft: Draft | null) {
  const map = host.sourceMap(true);
  const range = commentDraft(editor.state);
  if (!map || !range) return { error: "locate" as const };
  if (draft?.whole ?? editor.state.selection instanceof AllSelection) {
    return { from: 0, to: map.text.length, quote: map.text };
  }
  const exact = range.selection ? partOffsets(range.selection, map) : null;
  const exactFrom = exact ? exact.from : map.positionToOffset(range.from);
  const exactTo = exact ? exact.to : map.positionToOffset(range.to, "before");
  if (exactFrom == null || exactTo == null || exactTo <= exactFrom) return { error: "locate" as const };
  const { doc } = editor.state;
  const { from, to } = doc.resolve(range.from).sameParent(doc.resolve(range.to))
    ? { from: exactFrom, to: exactTo }
    : wholeLines(map, range, exactFrom, exactTo, doc);
  // A display formula's own lines end with the line ending and the blank lines after it, which are not the formula.
  const block = doc.nodeAt(range.from);
  const formula = block?.type.name === "latticeMathBlock" && range.to === range.from + block.nodeSize;
  const end = formula ? from + map.text.slice(from, to).replace(/[\r\n]+$/, "").length : to;
  const quote = map.text.slice(from, end);
  if (draft && quote !== draft.quote) return { error: "changed" as const };
  return { from, to: end, quote };
}

/**
 * Where the composer opens: under a picture or a block taken whole, else
 * under the line its passage starts on. A drawn block has no text on the
 * page to measure: its positions give the window's corner.
 */
function composerAnchor(editor: Editor): { box: DOMRect; placement: "bottom" | "bottom-start" } {
  const { selection, doc } = editor.state;
  const range = commentDraft(editor.state);
  // A passage that starts in a display formula has no first line: the composer opens under the formula.
  const formula = range && doc.nodeAt(range.from)?.type.name === "latticeMathBlock" ? range.from : null;
  const at = (range && drawnBlock(doc, range.from, range.to)?.from) ?? formula ?? (selection instanceof NodeSelection ? selection.from : null);
  const element = at == null ? null : editor.view.nodeDOM(at);
  if (element instanceof Element) {
    const box = drawnBox(element).getBoundingClientRect();
    // Under a block taller than half the window the composer would be out of sight: it stays over the block's lower part.
    const bottom = box.height > window.innerHeight / 2 ? Math.min(box.bottom, window.innerHeight / 2) : box.bottom;
    return { box: new DOMRect(box.left, box.top, box.width, Math.max(bottom - box.top, 0)), placement: "bottom-start" };
  }
  const line = editor.view.coordsAtPos(range?.from ?? selection.from);
  return { box: new DOMRect(line.left, line.top, 1, line.bottom - line.top), placement: "bottom" };
}

/**
 * A passage spanning more than one block (list items, paragraphs), taken out
 * to whole source lines at the ends the selection covers: the first line's
 * indent and markers (`  - *`) when the selection starts at that line's first
 * character shown, and the last line's closing syntax when it ends at that
 * line's last one. The note then quotes, and the agent can rewrite, those
 * blocks' Markdown whole, rather than a passage that starts inside one
 * item's syntax and ends inside another's. `range` is the selection in the
 * editor; `from` and `to` are its exact offsets in `map`'s text.
 */
function wholeLines(map: SourceMap, range: { from: number; to: number; selection?: PartSelection }, from: number, to: number, doc: ProseMirrorNode) {
  // An end inside a formula stays where it is: the line's edge would take the whole formula.
  const parts = range.selection?.parts ?? [];
  const startsInside = parts.some((part) => part.pos === range.from);
  const endsInside = parts.some((part) => part.pos + doc.nodeAt(part.pos)!.nodeSize === range.to);
  const { text } = map;
  let lineStart = text.lastIndexOf("\n", from - 1) + 1;
  if (lineStart === 0 && text.charCodeAt(0) === 0xfeff) lineStart = 1;
  let lineEnd = text.indexOf("\n", to);
  if (lineEnd < 0) lineEnd = text.length;
  else if (text[lineEnd - 1] === "\r") lineEnd -= 1;
  return {
    from: !startsInside && lineStart < from && map.offsetToPosition(lineStart, "forward") === range.from ? lineStart : from,
    to: !endsInside && lineEnd > to && map.offsetToPosition(lineEnd, "backward") === range.to ? lineEnd : to,
  };
}

export function CommentComposer({ editor, host }: { editor: Editor; host: ChromeHost }) {
  const { t } = useLingui();
  const request = useChromeRequest(host);
  const [draft, setDraft] = useState<Draft | null>(null);
  const [error, setError] = useState<"locate" | "changed" | null>(null);
  const [body, setBody] = useState("");
  const [intent, setIntent] = useState<AnnotationIntent | undefined>();
  const [progress, setProgress] = useState<NoteProgress>(null);
  // Set while Overleaf is taking the comment, which cannot be called back:
  // the composer holds it until it lands or fails, keeping what was typed.
  const savingRef = useRef(false);
  // Torn down with its editor (a tab or view switch) while Overleaf was
  // still taking the comment: what the send reports then has no composer.
  const goneRef = useRef(false);
  useEffect(() => {
    goneRef.current = false;
    return () => { goneRef.current = true; };
  }, []);
  const [dialog, setDialog] = useState<HTMLDivElement | null>(null);
  // Words left in a composer closed by Escape or a click outside, with the
  // Markdown range they were written on: reopening on that range restores them.
  const keptRef = useRef<{ from: number; to: number; body: string; intent?: AnnotationIntent } | null>(null);
  // The host's Annotate selection count last seen; null until the first
  // read, which is where counting starts and opens nothing.
  const askedRef = useRef<number | undefined | null>(null);

  // Runs after every render: the count arrives as a prop, which the host
  // keeps current before passive effects run.
  useEffect(() => {
    const asked = host.props().annotationComposer?.request;
    const seen = askedRef.current;
    askedRef.current = asked;
    if (typeof seen !== "number" || typeof asked !== "number" || asked === seen) return;
    if (!editor.state.selection.empty) requestComment(host);
  });

  useEffect(() => onAnnotateAsked(editor, () => requestComment(host)), [editor, host]);

  // A comment request marks the selection and opens the composer for it.
  useEffect(() => {
    if (request?.kind !== "comment" || savingRef.current) return;
    host.clear();
    const { selection } = editor.state;
    const whole = selection instanceof AllSelection;
    editor.view.dispatch(setCommentDraft(editor.state.tr, whole ? { from: 0, to: editor.state.doc.content.size } : selectionTextRange(editor)));
    const anchored = anchorDraft(editor, host, null);
    // A blank passage takes no note, as the source's Annotate opens nothing on one.
    if (host.props().annotationComposer && !("error" in anchored) && !anchored.quote.trim()) {
      editor.view.dispatch(setCommentDraft(editor.state.tr, null));
      return;
    }
    const kept = keptRef.current;
    const restore = !("error" in anchored) && kept?.from === anchored.from && kept.to === anchored.to;
    // Opening the composer from a request is this effect's whole job.
    setBody(restore ? kept.body : "");
    setIntent(restore ? kept.intent : undefined);
    setProgress(null);
    if ("error" in anchored) {
      setError(anchored.error ?? null);
      setDraft({ quote: "", whole, from: null });
    } else {
      setError(null);
      setDraft({ quote: anchored.quote, whole, from: anchored.from });
    }
  }, [editor, host, request]);

  useLayoutEffect(() => {
    if (!dialog || !draft) return;
    const { box, placement } = composerAnchor(editor);
    place(dialog, { getBoundingClientRect: () => box }, placement);
  }, [dialog, draft, editor]);

  const close = (refocus: boolean) => {
    setDraft(null);
    setError(null);
    setProgress(null);
    editor.view.dispatch(setCommentDraft(editor.state.tr, null));
    if (refocus) editor.view.focus();
  };
  // Escape or a click outside: close, keeping what was written for the same passage.
  const dismiss = (refocus: boolean) => {
    if (savingRef.current) return;
    const anchored = body.trim() || intent ? anchorDraft(editor, host, draft) : null;
    keptRef.current = anchored && !("error" in anchored) ? { from: anchored.from, to: anchored.to, body, intent } : null;
    close(refocus);
  };
  // The press still lands where it was aimed (the caret, a button), so the
  // editor is not refocused under it.
  useDismissOnOutsidePointer(draft ? dialog : null, () => dismiss(false));

  if (!draft) return null;
  const annotation = host.props().annotationComposer;
  // Cancel or a sent comment: what this passage kept is used up; words kept
  // for another passage stay.
  const finish = () => {
    const anchored = anchorDraft(editor, host, draft);
    const kept = keptRef.current;
    if (kept && !("error" in anchored) && kept.from === anchored.from && kept.to === anchored.to) keptRef.current = null;
    close(true);
  };
  const submit = (revise = false) => {
    const text = body.trim();
    if (!(text || (annotation && intent)) || savingRef.current) return;
    const anchored = anchorDraft(editor, host, draft);
    if ("error" in anchored) {
      setError(anchored.error ?? "locate");
      return;
    }
    host.props().onCreateComment?.(anchored.from, anchored.to, text, (next) => {
      savingRef.current = Boolean(next?.saving);
      if (goneRef.current) {
        if (next?.error) notifyError(t`Comments`, next.error);
        return;
      }
      if (next) setProgress(next);
      else finish();
    }, annotation ? { quote: anchored.quote, intent, revise } : undefined);
  };
  const saving = Boolean(progress?.saving);
  const message = error === "changed"
    ? t`The selected text changed. Select it again before commenting.`
    : error && t`Cannot precisely locate this selection in Markdown source. Switch to Source view to add a comment.`;
  // The form handles Escape (dismissing, as a popover does) and its own save keys.
  if (annotation) return createPortal(
    <div
      ref={setDialog}
      role="dialog"
      aria-label={t`Annotate`}
      className={`lx-md-comment-composer is-annotation ${popupMotionClassName}`}
      style={{ position: "fixed", left: 0, top: 0 }}
    >
      <AnnotationForm
        quote={draft.quote}
        location={draft.from == null ? null : annotation.location(draft.from)}
        body={body}
        intent={intent}
        error={message || progress?.error || null}
        status={progress?.saving}
        ready={!saving && error !== "locate"}
        canRevise={annotation.canRevise}
        onBodyChange={setBody}
        onIntentChange={setIntent}
        onCancel={() => dismiss(true)}
        onSave={submit}
      />
    </div>,
    document.body,
  );
  return createPortal(
    <div
      ref={setDialog}
      role="dialog"
      aria-label={t`Add comment`}
      className={`lx-md-comment-composer ${popupMotionClassName}`}
      style={{ position: "fixed", left: 0, top: 0 }}
      onKeyDown={(event) => {
        if (event.key !== "Escape" || event.nativeEvent.isComposing) return;
        event.preventDefault();
        dismiss(true);
      }}
    >
      {draft.quote && <blockquote className="lx-md-comment-quote">{blockName(draft.quote) ?? draft.quote}</blockquote>}
      {message && <p className="lx-md-comment-error" role="alert">{message}</p>}
      {progress?.error && <p className="lx-md-comment-error" role="alert">{progress.error}</p>}
      {progress?.saving && <p className="lx-md-comment-status" role="status">{progress.saving}</p>}
      <Textarea
        autoFocus
        aria-label={t`Comment`}
        value={body}
        rows={3}
        onChange={(event) => setBody(event.target.value)}
        onKeyDown={(event) => {
          if (event.nativeEvent.isComposing) return;
          if (event.key === "Enter" && (event.metaKey || event.ctrlKey)) {
            event.preventDefault();
            submit();
          }
        }}
      />
      <span className="lx-md-comment-actions">
        <Button variant="ghost" size="compact" disabled={saving} onClick={finish}>{t`Cancel`}</Button>
        <Button variant="tinted" size="compact" disabled={saving || !body.trim() || error === "locate"} onClick={() => submit()}>{t`Add comment`}</Button>
      </span>
    </div>,
    document.body,
  );
}
