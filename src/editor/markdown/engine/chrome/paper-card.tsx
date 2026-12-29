/**
 * A library paper's citation, hovered: the card the LaTeX editor's `\cite`
 * shows (citation-card.ts), with the chip's pencil. Why cited and the uses in
 * the paper are left out: both read a TeX document.
 */
import { useLayoutEffect, useReducer, useRef, type ComponentProps, type ReactNode, type Ref } from "react";
import { createPortal } from "react-dom";
import type { PaperSummary } from "../../../../app-types";
import { citationActionBar, copyKeyAction, fillCitationFace, gotoEntryAction, openPaperAction } from "../../../citation-card";

export function PaperCard({ paper, onOpen, onGotoEntry, edit, ref, ...card }: ComponentProps<"div"> & {
  paper: PaperSummary;
  onOpen: () => void;
  onGotoEntry?: () => void;
  edit: ReactNode;
}) {
  const body = useRef<HTMLDivElement | null>(null);
  const [bar, setBar] = useReducer((_: HTMLElement | null, next: HTMLElement) => next, null);
  const handlers = useRef({ onOpen, onGotoEntry });
  useLayoutEffect(() => {
    handlers.current = { onOpen, onGotoEntry };
  });
  const gotoOffered = Boolean(onGotoEntry);
  // A layout effect, so the card has its height when the caller's places it.
  useLayoutEffect(() => {
    const dom = body.current!;
    const open = () => handlers.current.onOpen();
    const key = paper.citationKey;
    dom.replaceChildren();
    fillCitationFace(dom, {
      key,
      title: paper.title,
      authors: paper.authors ?? "",
      venue: paper.venue ?? "",
      year: paper.year ?? "",
      source: paper,
      paper,
    }, open);
    const actions = citationActionBar([
      openPaperAction(open),
      gotoOffered ? gotoEntryAction(() => handlers.current.onGotoEntry?.()) : undefined,
      key ? copyKeyAction(key) : undefined,
    ]);
    dom.append(actions);
    setBar(actions);
  }, [paper, gotoOffered]);
  const attach = (node: HTMLDivElement | null) => {
    body.current = node;
    assign(ref, node);
  };
  return (
    // The pencil is portaled into the action bar. React bubbles enter and leave
    // along its own tree, so the portal is the card's child, or the pointer
    // reaching the pencil reads as leaving the card.
    <div {...card} ref={attach}>{bar && createPortal(edit, bar)}</div>
  );
}

function assign<T>(ref: Ref<T> | undefined, value: T | null) {
  if (typeof ref === "function") ref(value);
  else if (ref) ref.current = value;
}
