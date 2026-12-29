/**
 * Timed drafting on an editor page whose native owner holds the file (the
 * LaTeX Visual view in the Mac app): the page's side of `lattice-editor`'s
 * `DraftGate`. While a draft runs, the only local changes are insertions at
 * the writing point; outside changes (collaborators, the Agent, the disk)
 * come as ever and the point moves with them.
 */
import { closeCompletion, completionStatus } from "@codemirror/autocomplete";
import {
  Annotation, EditorSelection, EditorState, Prec, StateEffect, StateField, Transaction,
  type Extension, type TransactionSpec,
} from "@codemirror/state";
import { EditorView, keymap, type ViewUpdate } from "@codemirror/view";
import { isHostChange } from "../host-change";

type DraftRefusal = "delete" | "cut" | "undo";

/** The writer's text going in at the writing point; `replaced` is the letter a held key's accent takes the place of. */
const draftInsert = Annotation.define<{ replaced: string }>();
/** A composition made away from the writing point, being moved to it. */
const draftRelocation = Annotation.define<boolean>();

const setDraftPoint = StateEffect.define<number | null>();
/** A finished composition is the writer's: it ends at `point`. */
const commitComposition = StateEffect.define<{ point: number; text: string }>();

type Draft = {
  /** Where the next text goes; null when no draft runs. */
  point: number | null;
  /** The writer's last character, the only written one a held key may replace. */
  last: string;
  /** What the latest insertion took the place of: that letter, or nothing. */
  replaced: string;
  /** The text a composition has in the document, not yet the writer's. */
  composing: { from: number; to: number } | null;
};

const IDLE: Draft = { point: null, last: "", replaced: "", composing: null };

const draftField = StateField.define<Draft>({
  create: () => IDLE,
  update(value, transaction) {
    let { point } = value;
    for (const effect of transaction.effects) {
      if (!effect.is(setDraftPoint)) continue;
      if (effect.value === null) return IDLE;
      point = effect.value;
    }
    if (point === null) return IDLE;
    let { last, replaced, composing } = value;
    const insert = transaction.annotation(draftInsert);
    if (insert) {
      transaction.changes.iterChanges((_fromA, _toA, _fromB, toB, inserted) => {
        point = toB;
        last = lastCharacter(inserted.toString()) || last;
      });
      replaced = insert.replaced;
    } else if (transaction.docChanged && transaction.isUserEvent("input.type.compose") && !isHostChange(transaction)) {
      let from = composing ? transaction.changes.mapPos(composing.from, -1) : Number.POSITIVE_INFINITY;
      let to = composing ? transaction.changes.mapPos(composing.to, 1) : 0;
      transaction.changes.iterChanges((_fromA, _toA, fromB, toB) => {
        from = Math.min(from, fromB);
        to = Math.max(to, toB);
      });
      // Text composed at the point stays ahead of it until it is committed.
      point = transaction.changes.mapPos(point, -1);
      replaced = "";
      composing = { from, to };
    } else if (transaction.docChanged) {
      point = transaction.changes.mapPos(point, 1);
      composing = composing && {
        from: transaction.changes.mapPos(composing.from, 1),
        to: transaction.changes.mapPos(composing.to, -1),
      };
    }
    for (const effect of transaction.effects) {
      if (!effect.is(commitComposition)) continue;
      point = effect.value.point;
      last = lastCharacter(effect.value.text) || last;
      composing = null;
    }
    return { point, last, replaced, composing };
  },
});

const lastCharacter = (text: string) => Array.from(text).at(-1) ?? "";

/* eslint-disable lingui/no-unlocalized-strings -- letters of the writer's text and Unicode form names */
/** The held-key letters Unicode does not build from the plain one. */
const UNDECOMPOSED: Record<string, string> = { æ: "a", Æ: "A", œ: "o", Œ: "O", ø: "o", Ø: "O", ß: "s", ẞ: "S", ł: "l", Ł: "L" };

/** Whether `text` is `letter` with what macOS's press-and-hold puts on it (`draft.rs` holds the same rule). */
function isAccent(letter: string, text: string): boolean {
  const [accented, ...rest] = text.normalize("NFC");
  return /^[a-z]$/i.test(letter) && accented !== undefined && rest.length === 0 && accented !== letter
    && (accented.normalize("NFD")[0] === letter || UNDECOMPOSED[accented] === letter);
}
/* eslint-enable lingui/no-unlocalized-strings */

export const draftPoint = (state: EditorState): number | null => state.field(draftField, false)?.point ?? null;

/** Start a draft writing at `point`, correct the point, or end the draft with null. */
export function setDraft(point: number | null): TransactionSpec {
  return { effects: setDraftPoint.of(point) };
}

/** `text` put in at the writing point, the caret after it. */
function insertion(state: EditorState, text: string, replaced = ""): TransactionSpec {
  const point = state.field(draftField).point!;
  const from = point - replaced.length;
  return {
    changes: { from, to: point, insert: text },
    selection: EditorSelection.cursor(from + state.toText(text).length),
    annotations: draftInsert.of({ replaced }),
    userEvent: "input.type",
    scrollIntoView: true,
  };
}

/** Type or paste `text` while a draft runs. */
function writeDraft(view: EditorView, text: string, replaced = ""): void {
  view.dispatch(insertion(view.state, text.replace(/\r\n?/g, "\n"), replaced));
}

function refusalOf(transaction: Transaction): DraftRefusal | null {
  if (transaction.isUserEvent("delete.cut")) return "cut";
  if (transaction.isUserEvent("delete")) return "delete";
  if (transaction.isUserEvent("undo") || transaction.isUserEvent("redo")) return "undo";
  return null;
}

/** A bound key that only writes its own text, as the editor's bindings for it would not: theirs pair, step over or indent. */
const writes = (text: (view: EditorView) => string) => (view: EditorView) => {
  if (draftPoint(view.state) === null) return false;
  writeDraft(view, text(view));
  return true;
};

const newline = writes((view) => {
  const point = draftPoint(view.state)!;
  const line = view.state.doc.lineAt(point);
  return `\n${/^[ \t]*/.exec(line.text.slice(0, point - line.from))![0]}`;
});

/** Whether `transaction` only composes: new text, or changes inside the composition's own. */
function composesOnly(transaction: Transaction): boolean {
  if (!transaction.isUserEvent("input.type.compose")) return false;
  const composing = transaction.startState.field(draftField).composing;
  let ok = true;
  transaction.changes.iterChanges((from, to) => {
    if (from !== to && !(composing && from >= composing.from && to <= composing.to)) ok = false;
  });
  return ok;
}

function filter(refused: (kind: DraftRefusal) => void): Extension {
  return EditorState.transactionFilter.of((transaction) => {
    if (!transaction.docChanged || draftPoint(transaction.startState) === null) return transaction;
    if (isHostChange(transaction) || transaction.annotation(draftRelocation) || composesOnly(transaction)) return transaction;
    const insert = transaction.annotation(draftInsert);
    if (insert) {
      // Rebuilt from the text alone: a later filter's additions (indenting,
      // unwrapping a pair) would change what is written.
      let text = "";
      transaction.changes.iterChanges((_fromA, _toA, _fromB, _toB, inserted) => { text ||= inserted.toString(); });
      return [insertion(transaction.startState, text, insert.replaced)];
    }
    const kind = refusalOf(transaction);
    if (kind) refused(kind);
    return [];
  });
}

/** Commit the composition, moving one made away from the writing point to it. */
export function settleComposition(view: EditorView): void {
  const { composing, point } = view.state.field(draftField);
  if (point === null || !composing) return;
  const text = view.state.sliceDoc(composing.from, composing.to);
  if (composing.from === point) {
    view.dispatch({ effects: commitComposition.of({ point: composing.to, text }) });
    return;
  }
  // Where the text ends once the composed copy is out of the way.
  const end = point > composing.from ? point : point + text.length;
  view.dispatch({
    changes: [{ from: composing.from, to: composing.to }, { from: point, insert: text }],
    selection: EditorSelection.cursor(end),
    effects: commitComposition.of({ point: end, text }),
    annotations: draftRelocation.of(true),
    userEvent: "input.type",
    scrollIntoView: true,
  });
}

/**
 * What the page sends its owner for an edit. While a draft runs an edit names
 * `at`, the writing point in `base`, for the owner to check the text around it;
 * a composition under way is held until it is committed, so the owner only
 * ever sees the writer's finished text.
 */
export type PageEdit = { source: string; base: string; at?: number; replaced?: string };

export function draftOutbox(post: (edit: PageEdit, view: EditorView) => void) {
  let held: string | null = null;
  const send = (view: EditorView, source: string, base: string, force = false) => {
    const draft = view.state.field(draftField, false);
    if (!draft || draft.point === null) {
      held = null;
      post({ source, base }, view);
    } else if (draft.composing || (view.composing && !force)) {
      held ??= base;
    } else {
      const from = held ?? base;
      held = null;
      if (source === from) return;
      post({ source, base: from, at: draft.point - (source.length - from.length), replaced: draft.replaced }, view);
    }
  };
  return {
    change: send,
    /** Send what a composition held back: once it is over, or with `force` as the page hands over. */
    flush(view: EditorView, force = false) {
      if (held !== null) send(view, view.state.doc.toString(), held, force);
    },
  };
}

export type DraftHost = {
  /** A key did nothing because it would change written text. */
  refused: (kind: DraftRefusal) => void;
  /** A composition started or ended: the draft's time waits for it. */
  composing: (composing: boolean, view: EditorView) => void;
};

/**
 * The write door and the lock, ahead of every other extension: typing, Enter
 * and paste go in at the writing point as plain text (no pairs closed, no
 * environment completed, no selection replaced), and any other local change is
 * dropped.
 */
export function draftGate(host: DraftHost): Extension {
  return Prec.highest([
    draftField,
    filter(host.refused),
    EditorView.inputHandler.of((view, from, to, text) => {
      if (draftPoint(view.state) === null || view.composing || view.compositionStarted) return false;
      const { point, last, composing } = view.state.field(draftField);
      // WebKit's last word of a composition can be read after it has ended.
      if (composing) {
        view.dispatch({ changes: { from, to, insert: text }, selection: EditorSelection.cursor(from + text.length), userEvent: "input.type.compose" });
        return true;
      }
      // macOS replaces the letter just typed when a held key picks an accented one.
      const accent = to > from && to === point && view.state.sliceDoc(from, to) === last && isAccent(last, text);
      // Typing over a selection adds at the point; no other replacement is the writer's.
      const { main } = view.state.selection;
      if (!accent && from < to && (!text || from !== main.from || to !== main.to)) {
        host.refused("delete");
        return true;
      }
      writeDraft(view, text, accent ? last : "");
      return true;
    }),
    keymap.of([
      { key: "Enter", run: newline, shift: newline },
      // The LaTeX editor binds these characters, so the browser never types them.
      ...["$", "{", "}"].map((key) => ({ key, run: writes(() => key) })),
      { key: "Tab", run: (view) => draftPoint(view.state) !== null },
      // The history commands the host's `history()` binds dispatch past every filter.
      // eslint-disable-next-line lingui/no-unlocalized-strings -- CodeMirror key names
      ...["Mod-u", "Mod-Shift-u", "Alt-u"].map((key) => ({
        key,
        run: (view: EditorView) => {
          if (draftPoint(view.state) === null) return false;
          host.refused("undo");
          return true;
        },
      })),
    ]),
    EditorView.domEventHandlers({
      // Plain text only; an image is not imported, as that would write a file.
      paste(event, view) {
        if (draftPoint(view.state) === null) return false;
        event.preventDefault();
        const text = event.clipboardData?.getData("text/plain");
        if (text) writeDraft(view, text);
        return true;
      },
      // Stopped before CodeMirror writes the clipboard, which a refused cut must leave alone.
      cut(event, view) {
        if (draftPoint(view.state) === null) return false;
        event.preventDefault();
        host.refused("cut");
        return true;
      },
      // The system's Undo and Redo, which `history()` would take.
      beforeinput(event, view) {
        if (draftPoint(view.state) === null || (event.inputType !== "historyUndo" && event.inputType !== "historyRedo")) return false;
        event.preventDefault();
        host.refused("undo");
        return true;
      },
      // Text dragged within the page would move written words.
      drop(event, view) {
        if (draftPoint(view.state) === null) return false;
        event.preventDefault();
        return true;
      },
      compositionstart(_event, view) {
        if (draftPoint(view.state) === null) return false;
        // One that ended a moment ago is the writer's before the next begins.
        settleComposition(view);
        const point = draftPoint(view.state)!;
        const { main, ranges } = view.state.selection;
        // As in the source editor, a composition is written at the point, over no selection.
        if (ranges.length > 1 || !main.empty || main.head !== point) {
          view.dispatch({ selection: EditorSelection.cursor(point), scrollIntoView: true });
        }
        host.composing(true, view);
        return false;
      },
      compositionend(_event, view) {
        if (draftPoint(view.state) === null) return false;
        // CodeMirror reads the committed text after this event.
        window.setTimeout(() => {
          if (!view.dom.isConnected || view.compositionStarted || draftPoint(view.state) === null) return;
          settleComposition(view);
          host.composing(false, view);
        });
        return false;
      },
    }),
    EditorView.updateListener.of((update: ViewUpdate) => {
      if (draftPoint(update.state) === null || completionStatus(update.state) === null) return;
      queueMicrotask(() => closeCompletion(update.view));
    }),
  ]);
}
