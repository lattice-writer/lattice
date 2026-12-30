/** Annotate, or Comment, on a picture's or a page's own buttons, which the node views draw without the page's chrome. */
/* eslint-disable react-refresh/only-export-components -- the button, its context and its event belong together */
import { createContext, useContext } from "react";
import { useLingui } from "@lingui/react/macro";
import { NodeSelection } from "@tiptap/pm/state";
import type { Editor } from "@tiptap/react";
import { MessageSquareText } from "lucide-react";
import { IconButton } from "../../../../components/ui/icon-button";

/** What the host calls its notes, as the block menu names them; null where it takes none. */
export const Annotatable = createContext<"annotate" | "comment" | null>(null);

const ASK = "lx-annotate";

/** Hear a button's ask: the node is selected, and `open` opens the note on it. */
export function onAnnotateAsked(editor: Editor, open: () => void) {
  const element = editor.view.dom;
  const ask = (event: Event) => {
    editor.view.dispatch(editor.state.tr.setSelection(NodeSelection.create(editor.state.doc, (event as CustomEvent<number>).detail)));
    open();
  };
  element.addEventListener(ASK, ask);
  return () => element.removeEventListener(ASK, ask);
}

export function AnnotateButton({ editor, getPos }: { editor: Editor; getPos: () => number | undefined }) {
  const { t } = useLingui();
  const annotatable = useContext(Annotatable);
  if (!annotatable) return null;
  const label = annotatable === "annotate" ? t`Annotate` : t`Comment`;
  return (
    <IconButton
      size="compact"
      tooltip={false}
      label={label}
      onClick={() => {
        const position = getPos();
        if (typeof position === "number") editor.view.dom.dispatchEvent(new CustomEvent(ASK, { detail: position }));
      }}
    >
      <MessageSquareText aria-hidden="true" />
    </IconButton>
  );
}
