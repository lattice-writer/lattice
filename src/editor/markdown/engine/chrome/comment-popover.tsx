/**
 * The card of the comment whose highlight or annotation pin the pointer or
 * focus is on (spec R-SRC-7). It sits over the whole passage, pin included,
 * and stays while the pointer is anywhere on it or crossing the gap to the
 * card; Escape, a scroll, a click or unmounting closes it, and a click in the
 * passage opens the thread when the host gives `onEditorCommentClick`.
 *
 * With `commentActions` it is the source's and the PDF's card, which resolves
 * and replies. A click on a pin, a reply or a Resolve keeps it in place until
 * Escape or a click outside; a button on it opens the note
 * (`onOpenAnnotation`). Without them it only shows the thread, and a pin's
 * click opens the note.
 */
import { useEffect, useEffectEvent, useLayoutEffect, useReducer } from "react";
import { createPortal } from "react-dom";
import type { Editor } from "@tiptap/core";
import { CommentCard as ThreadCard, CommentPreview } from "../../../comments/comment-card";
import { useDismissOnOutsidePointer } from "../../../../hooks/use-dismiss-on-outside-pointer";
import { popupMotionClassName } from "../../../../components/ui/popup-motion";
import { commentCardId } from "../source-overlays";
import type { ChromeHost } from "./chrome-host";
import { around, layerOf, markOf, passageBox, place, useCloseOffTheWay } from "./popover";

/** The comments whose highlight, or margin pin (annotation-margin.tsx), is at `target`. */
function commentAt(target: EventTarget | null): { ids: string[]; pin: boolean } | null {
  const pin = markOf(target, "data-lx-comment-pin");
  if (pin) return { ids: pin.dataset.lxCommentPin!.split(" "), pin: true };
  const mark = markOf(target, "data-lx-comment");
  return mark ? { ids: [mark.dataset.lxComment!], pin: false } : null;
}

type OpenComments = {
  /** The notes under the pointer: a margin pin's line may start several. */
  ids: string[];
  /** Opened by hovering, so the pointer moving off its way closes it. */
  pointer: boolean;
  /** Kept in place: a pin was clicked, or a thread on it is being acted on. */
  pinned: boolean;
};

type Open = OpenComments | null;

/** The thread card for the comment highlight or pin under the pointer or focus. */
export function CommentCard({ editor, host }: { editor: Editor; host: ChromeHost }) {
  const [open, setOpen] = useReducer(
    (current: Open, next: Open | ((current: Open) => Open)) => (typeof next === "function" ? next(current) : next),
    null,
  );
  const [card, setCard] = useReducer((_: HTMLDivElement | null, next: HTMLDivElement | null) => next, null);
  // The highlight names this card in its own attributes (R-SRC-7): the editor draws it, so it is never touched here.
  const id = open ? commentCardId(open.ids[0]!) : "";

  useEffect(() => {
    const layer = layerOf(editor.view.dom);
    const same = (current: OpenComments | null, ids: string[]) => current?.ids.join(" ") === ids.join(" ");
    // Each piece of the passage the pointer crosses fires again; the card
    // already open for it is left as it is.
    const hover = (event: MouseEvent) => {
      const hit = commentAt(event.target);
      if (hit) setOpen((current) => (current?.pinned || (same(current, hit.ids) && current?.pointer) ? current : { ids: hit.ids, pointer: true, pinned: false }));
    };
    const focus = (event: FocusEvent) => {
      const hit = commentAt(event.target);
      if (hit) setOpen((current) => (current?.pinned || same(current, hit.ids) ? current : { ids: hit.ids, pointer: false, pinned: false }));
    };
    const click = (event: MouseEvent) => {
      const hit = commentAt(event.target);
      if (!hit) return;
      const { commentActions, onEditorCommentClick, onOpenAnnotation } = host.props();
      if (hit.pin && commentActions) return setOpen({ ids: hit.ids, pointer: false, pinned: true });
      setOpen(null);
      const opens = hit.pin ? (onOpenAnnotation ?? onEditorCommentClick) : onEditorCommentClick;
      opens?.(hit.ids[0]!);
    };
    layer.addEventListener("mouseover", hover);
    layer.addEventListener("focusin", focus);
    layer.addEventListener("click", click);
    return () => {
      layer.removeEventListener("mouseover", hover);
      layer.removeEventListener("focusin", focus);
      layer.removeEventListener("click", click);
    };
  }, [editor, host]);

  const shown = open ? (host.props().editorComments ?? []).filter((comment) => open.ids.includes(comment.id)) : [];
  const actions = host.props().commentActions;
  const box = () => {
    const boxes = (open?.ids ?? []).map((each) => passageBox(editor.view.dom, each)).filter((each) => each !== null);
    return boxes.length ? around(boxes) : null;
  };
  const replace = useEffectEvent(() => {
    if (card && open) place(card, { getBoundingClientRect: () => box() ?? new DOMRect() });
  });
  useLayoutEffect(() => {
    replace();
  }, [card, open, shown.length]);
  const scrolled = useEffectEvent((event: Event) => {
    if (event.target instanceof Node && card?.contains(event.target)) return;
    // A pinned card goes with its passage; a hover's is done with once the page moves.
    if (open?.pinned) replace();
    else setOpen(null);
  });
  const escaped = useEffectEvent((event: KeyboardEvent) => {
    // Inside the card Escape is the card's: a reply being written goes first.
    if (event.key === "Escape" && !(event.target instanceof Node && card?.contains(event.target))) setOpen(null);
  });
  useEffect(() => {
    if (!open) return;
    const scroll = (event: Event) => scrolled(event);
    const key = (event: KeyboardEvent) => escaped(event);
    document.addEventListener("scroll", scroll, true);
    document.addEventListener("keydown", key, true);
    return () => {
      document.removeEventListener("scroll", scroll, true);
      document.removeEventListener("keydown", key, true);
    };
  }, [open]);
  useCloseOffTheWay(open?.pointer && !open.pinned ? card : null, box, () => setOpen(null));
  useDismissOnOutsidePointer(open?.pinned ? card : null, () => setOpen(null));

  if (!open || !shown.length) return null;
  const pin = () => setOpen((current) => (current && !current.pinned ? { ...current, pinned: true } : current));
  const openNote = host.props().onOpenAnnotation ?? host.props().onEditorCommentClick;
  return createPortal(
    <div
      ref={setCard}
      id={id}
      role={actions ? undefined : "tooltip"}
      className={`lx-md-comment-card ${popupMotionClassName}`}
      style={{ position: "fixed", left: 0, top: 0 }}
    >
      {actions ? (
        <ThreadCard
          key={open.ids.join(" ")}
          still
          comments={shown}
          author={actions.author}
          onResolve={actions.onResolve}
          onReply={actions.onReply}
          onResolving={pin}
          onReplyStart={pin}
          onOpen={openNote && ((note) => {
            setOpen(null);
            openNote(note);
          })}
          onClose={() => setOpen(null)}
        />
      ) : <CommentPreview comments={shown} />}
    </div>,
    document.body,
  );
}
