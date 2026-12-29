/** The card of the comment whose highlight or annotation pin the pointer or focus is on (spec R-SRC-7). */
import { useEffect, useLayoutEffect, useReducer } from "react";
import { createPortal } from "react-dom";
import type { Editor } from "@tiptap/core";
import { CommentPreview } from "../../../comments/comment-card";
import { popupMotionClassName } from "../../../../components/ui/popup-motion";
import { commentCardId } from "../source-overlays";
import type { ChromeHost } from "./chrome-host";
import { markOf, passageBox, place, useCloseOffTheWay } from "./popover";

/** The comment whose highlight, or annotation pin (source-overlays.ts), is at `target`. */
function commentAt(target: EventTarget | null): { id: string; mark: HTMLElement; pin: boolean } | null {
  const pin = markOf(target, "data-lx-comment-pin");
  if (pin) return { id: pin.dataset.lxCommentPin!, mark: pin, pin: true };
  const mark = markOf(target, "data-lx-comment");
  return mark ? { id: mark.dataset.lxComment!, mark, pin: false } : null;
}

type Open = { id: string; pointer: boolean } | null;

/** The thread card for the comment highlight under the pointer or focus. */
export function CommentCard({ editor, host }: { editor: Editor; host: ChromeHost }) {
  // `pointer`: opened by hovering, so the pointer moving off its way closes it.
  const [open, setOpen] = useReducer(
    (current: Open, next: Open | ((current: Open) => Open)) => (typeof next === "function" ? next(current) : next),
    null,
  );
  const [card, setCard] = useReducer((_: HTMLDivElement | null, next: HTMLDivElement | null) => next, null);
  // The highlight names this card in its own attributes (R-SRC-7): the editor draws it, so it is never touched here.
  const id = open ? commentCardId(open.id) : "";

  useEffect(() => {
    const surface = editor.view.dom;
    // Each piece of the passage the pointer crosses fires again; the card
    // already open for it is left as it is.
    const hover = (event: MouseEvent) => {
      const hit = commentAt(event.target);
      if (hit) setOpen((current) => (current?.id === hit.id && current.pointer ? current : { id: hit.id, pointer: true }));
    };
    const focus = (event: FocusEvent) => {
      const hit = commentAt(event.target);
      if (hit) setOpen((current) => (current?.id === hit.id ? current : { id: hit.id, pointer: false }));
    };
    const key = (event: KeyboardEvent) => {
      if (event.key === "Escape" && markOf(event.target, "data-lx-comment")) setOpen(null);
    };
    const click = (event: MouseEvent) => {
      const hit = commentAt(event.target);
      if (!hit) return;
      setOpen(null);
      const { onEditorCommentClick, onOpenAnnotation } = host.props();
      const opens = hit.pin ? (onOpenAnnotation ?? onEditorCommentClick) : onEditorCommentClick;
      opens?.(hit.id);
    };
    const close = () => setOpen(null);
    surface.addEventListener("mouseover", hover);
    surface.addEventListener("focusin", focus);
    surface.addEventListener("keydown", key);
    surface.addEventListener("click", click);
    document.addEventListener("scroll", close, true);
    return () => {
      surface.removeEventListener("mouseover", hover);
      surface.removeEventListener("focusin", focus);
      surface.removeEventListener("keydown", key);
      surface.removeEventListener("click", click);
      document.removeEventListener("scroll", close, true);
    };
  }, [editor, host]);

  const comment = open ? host.props().editorComments?.find((candidate) => candidate.id === open.id) ?? null : null;
  useLayoutEffect(() => {
    if (!card || !open || !comment) return;
    const surface = editor.view.dom;
    place(card, { getBoundingClientRect: () => passageBox(surface, open.id) ?? new DOMRect() });
  }, [card, comment, editor, open]);
  useCloseOffTheWay(open?.pointer ? card : null, () => (open ? passageBox(editor.view.dom, open.id) : null), () => setOpen(null));

  if (!open || !comment) return null;
  return createPortal(
    <div
      ref={setCard}
      id={id}
      role="tooltip"
      className={`lx-md-comment-card ${popupMotionClassName}`}
      style={{ position: "fixed", left: 0, top: 0 }}
    >
      <CommentPreview comments={[comment]} />
    </div>,
    document.body,
  );
}
