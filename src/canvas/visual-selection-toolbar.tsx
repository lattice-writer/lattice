/**
 * LaTeX Visual mode's selection toolbar and note form: the source editor's own,
 * over the drawn page (the GPUI app's island). The app makes the highlights and
 * keeps the notes (`VisualSelectionHost`): it holds the writer's highlighters
 * and knows whether the document can wrap them.
 */
import { useCallback, useEffect, useLayoutEffect, useReducer, useRef, useSyncExternalStore } from "react";
import { useLingui } from "@lingui/react/macro";
import type { EditorView, ViewUpdate } from "@codemirror/view";
import { AnnotationComposer, type AnnotationDraft } from "./annotation-composer";
import { applySourceSelectionEdit, editAndFocus } from "./source-selection-edits";
import { useSelectionToolbar, useSelectionToolbarOnScreen, toolbarPlacement } from "./use-selection-toolbar";
import type { EditorCommentDraft } from "../editor/comments/editor-comments";
import { LatexSelectionToolbar, type LatexSelectionAction } from "../editor/latex/latex-selection-toolbar";
import { documentHighlightColors } from "../editor/latex/latex-highlights";
import { formatsApply } from "../editor/latex/visual/visual-format-scope";
import { pointerSelecting } from "../editor/pointer-selection";

/** A highlight's edit, in UTF-16 offsets of the file. */
export type HighlightEdit = { changes: { from: number; to: number; insert: string }[]; anchor: number; head: number };

export type VisualSelectionHost = {
  /** The pen's edit over `from..to`, a null colour taking the highlight off; null when there is none. */
  highlight: (from: number, to: number, color: string | null) => Promise<HighlightEdit | null>;
  /** Keeps a note; false when the store could not, having said why itself. Rejects with the form's error. */
  annotate: (note: Pick<AnnotationDraft, "from" | "to" | "quote" | "body" | "intent"> & { revise: boolean }) => Promise<boolean>;
  /** Keeps the passage a note is being written on marked while its form is open. */
  markDraft: (view: EditorView, draft: EditorCommentDraft | null) => void;
  /** Calls `open` at the app's Annotate selection; returns what stops it. */
  onAnnotateRequest: (open: () => void) => () => void;
};

async function highlight(view: EditorView, host: VisualSelectionHost, from: number, to: number, color: string | null) {
  const before = view.state.doc;
  const edit = await host.highlight(from, to, color);
  // Typing while the app answered moved the offsets it answered with.
  if (edit && view.state.doc === before) {
    editAndFocus(view, { changes: edit.changes, selection: { anchor: edit.anchor, head: edit.head }, userEvent: "input.format" });
  } else {
    view.focus();
  }
}

type Note = AnnotationDraft | null;
const noteReducer = (note: Note, next: Note | ((current: Note) => Note)) => typeof next === "function" ? next(note) : next;

export function useVisualSelectionToolbar(view: EditorView | null, path: string, host: VisualSelectionHost) {
  const { t } = useLingui();
  const toolbar = useSelectionToolbar();
  const { store, dismiss, update, follow } = toolbar;
  const viewRef = useRef(view);
  useLayoutEffect(() => { viewRef.current = view; }, [view]);
  useSelectionToolbarOnScreen(toolbar, viewRef, path, false);
  const placement = useSyncExternalStore(store.subscribe, () => toolbarPlacement(store.getState()));
  const [draft, setDraft] = useReducer(noteReducer, null);
  const drafts = useRef(0);
  const saving = useRef(false);

  const onUpdate = useCallback((editorUpdate: ViewUpdate) => {
    // A drag is reported once, when its press ends.
    if (pointerSelecting(editorUpdate.view)) return;
    if (editorUpdate.selectionSet && !editorUpdate.view.hasFocus) dismiss();
    else follow(editorUpdate, path);
  }, [dismiss, follow, path]);

  // The keyboard leaving the page for the app's own controls changes nothing in the editor.
  useEffect(() => {
    const returned = () => {
      const current = viewRef.current;
      if (current?.hasFocus) update(current, path);
    };
    window.addEventListener("blur", dismiss);
    window.addEventListener("focus", returned);
    return () => {
      window.removeEventListener("blur", dismiss);
      window.removeEventListener("focus", returned);
    };
  }, [dismiss, path, update]);

  const close = () => {
    setDraft(null);
    if (view) host.markDraft(view, null);
  };

  // From the editor's selection, not the toolbar's placement: the app's command
  // takes the keyboard from the page, which puts the toolbar away.
  const annotate = useCallback(() => {
    if (!view) return;
    const { from, to } = view.state.selection.main;
    const quote = view.state.sliceDoc(from, to);
    if (quote.trim()) {
      const next: AnnotationDraft = {
        id: ++drafts.current, path, from, to, quote, body: "", error: null,
        line: view.state.doc.lineAt(from).number,
        prefix: view.state.sliceDoc(Math.max(0, from - 32), from),
        suffix: view.state.sliceDoc(to, Math.min(view.state.doc.length, to + 32)),
      };
      setDraft(next);
      host.markDraft(view, next);
    }
    dismiss();
  }, [dismiss, host, path, view]);
  const { onAnnotateRequest } = host;
  useEffect(() => onAnnotateRequest(annotate), [annotate, onAnnotateRequest]);

  const onAction = (action: LatexSelectionAction, value?: string) => {
    if (!view || !placement) return;
    const { from, to } = view.state.selection.main;
    if (from !== placement.from || to !== placement.to || from === to) return dismiss();
    if (action === "comment") return annotate();
    // The toolbar offers no agent actions here (`canProofread` is off).
    if (action === "proofread" || action === "polish" || action === "rewrite") return;
    if (action === "highlight" || action === "unhighlight") {
      void highlight(view, host, from, to, action === "highlight" ? value ?? null : null);
      return;
    }
    applySourceSelectionEdit(view, action, value);
    update(view, path);
  };

  const save = (revise: boolean) => {
    if (!draft || saving.current) return;
    saving.current = true;
    const { from, to, quote, body, intent } = draft;
    void host.annotate({ from, to, quote, body, intent, revise }).then(
      // A store that could not keep the note says why itself, and the form stays.
      (saved) => { if (saved) close(); },
      (error: unknown) => setDraft((current) => current && { ...current, error: error instanceof Error ? error.message : String(error) }),
    ).finally(() => { saving.current = false; });
  };

  const formats = view && placement ? formatsApply(view.state, placement.from, placement.to) : false;
  const elements = view && (
    <>
      {placement && (
        <LatexSelectionToolbar
          position={placement.position}
          label={formats ? undefined : t`Annotate`}
          canComment
          commentOnly={!formats}
          highlight={placement.highlight}
          formats={placement.latexFormats}
          sample={view.state.sliceDoc(placement.from, placement.to)}
          documentColors={documentHighlightColors(view.state.doc.toString())}
          onAction={onAction}
          onDismiss={dismiss}
        />
      )}
      {draft && (
        <AnnotationComposer
          key={draft.id}
          draft={draft}
          view={view}
          anchorKey={path}
          canRevise
          onChange={(change) => setDraft((current) => current && { ...current, ...change, error: null })}
          // A press elsewhere keeps a note with words in it open.
          onCancel={(outside) => { if (!outside || !draft.body.trim()) close(); }}
          onSave={save}
        />
      )}
    </>
  );
  return { onUpdate, elements };
}
