/**
 * A drafting page's end of the talk with the owner of its file: what the owner
 * says (the writing point, `doc:flush`) and what goes back to it, in order.
 */
import type { EditorView, ViewUpdate } from "@codemirror/view";
import { isHostChange } from "../host-change";
import { draftGate, draftOutbox, draftPoint, setDraft, settleComposition, type PageEdit } from "./draft-gate";

/** The running draft's writing point, and the text of the file it is a point in. */
export type PageDraft = { point: number; source: string };

export function draftPage(post: (type: string, payload?: unknown) => void, send: (edit: PageEdit) => void) {
  let view: EditorView | null = null;
  let draft: PageDraft | null = null;
  const outbox = draftOutbox(send);

  // A point in other text than the editor holds (a keystroke or a composition
  // the owner has not had yet) is left: the editor's own, moved with each
  // change, stands until the two agree.
  const apply = () => {
    if (!view) return;
    // The page's styles put away what would change written text.
    view.dom.ownerDocument.documentElement.toggleAttribute("data-drafting", draft !== null);
    const current = draftPoint(view.state);
    if (!draft) {
      if (current !== null) view.dispatch(setDraft(null));
    } else if (current !== draft.point && (current === null || draft.source === view.state.doc.toString())) {
      view.dispatch(setDraft(Math.min(draft.point, view.state.doc.length)));
    }
  };
  const set = (next: PageDraft | null) => {
    draft = next;
    apply();
  };

  return {
    /** Ahead of every other extension. */
    extension: draftGate({
      refused: (kind) => post("tex:draft-refused", { kind }),
      // Committed text reaches the owner before it hears the composition is over.
      composing: (composing, editor) => {
        outbox.flush(editor);
        post("tex:draft-composing", { composing });
      },
    }),
    attach(editor: EditorView) {
      view = editor;
      apply();
    },
    set,
    /** A document opened: a composition the owner last heard of died with the page that had it. */
    open(next: PageDraft | null) {
      set(next);
      if (next) post("tex:draft-composing", { composing: false });
    },
    changed(source: string, base: string) {
      if (view) outbox.change(view, source, base);
    },
    /** Outside text the editor just took may be what the writing point was given for. */
    updated({ transactions }: Pick<ViewUpdate, "transactions">) {
      if (draft && transactions.some(isHostChange)) queueMicrotask(apply);
    },
    /** The page is being hidden or closed: hand over what it composes, then say so. */
    flush() {
      if (view && draftPoint(view.state) !== null) {
        settleComposition(view);
        outbox.flush(view, true);
        post("tex:draft-composing", { composing: false });
      }
      post("doc:flushed");
    },
  };
}
