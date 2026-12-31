//! The one door local typing has into a file during timed drafting.
//!
//! For the whole session the editor is read-only, which drops its editing
//! keys and stops Vim's commands. Typing reaches the buffer only here:
//! [`DraftGate`] takes the editor's place as the platform's text input handler,
//! and for each write moves the caret to the writing point, unlocks, hands the
//! text to the editor, locks again and checks that nothing but the new text
//! changed, all within one synchronous call. Collaborators, the Agent and the
//! disk write the buffer directly, which read-only does not stop.
//!
//! Accepting a completion is the one other write. The menu's options are cut to
//! what each adds at the writing point (`crate::completion`), and the editor is
//! unlocked for the accept and checked the same way.
//!
//! Everything else that would write is stopped by [`crate::write`], which
//! reads the drafted files from here; this is the one writer it does not ask.

#![allow(clippy::disallowed_methods)]

use std::{
    collections::HashMap,
    ops::Range,
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};

use editor::{Editor, EditorSettings, SelectionEffects, actions::ConfirmCompletion};
use gpui::{
    App, BorrowAppContext as _, Bounds, Context, DispatchPhase, ElementInputHandler, Entity,
    EntityId, EntityInputHandler, FocusHandle, Global, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Point, TextInputConfiguration, UTF16Selection, Window,
};
use language::{Buffer, BufferSnapshot};
use settings::Settings as _;
use unicode_normalization::UnicodeNormalization as _;

/// The buffers being drafted, shared with the permits a command writes under
/// from other threads.
#[derive(Clone, Default)]
pub(crate) struct Drafts(Arc<Mutex<HashMap<EntityId, Drafted>>>);

impl Drafts {
    fn all(&self) -> MutexGuard<'_, HashMap<EntityId, Drafted>> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub(crate) fn files(&self) -> Vec<PathBuf> {
        self.all()
            .values()
            .map(|drafted| drafted.file.clone())
            .collect()
    }
}

#[derive(Default)]
struct Drafting(Drafts);

impl Global for Drafting {}

struct Drafted {
    file: PathBuf,
    point: language::Anchor,
    /// A completion went in since the gate last looked.
    accepted: bool,
}

pub(crate) fn drafts(cx: &mut App) -> Drafts {
    cx.default_global::<Drafting>().0.clone()
}

/// Whether `buffer` is being drafted. Ask [`crate::write`] before changing one.
pub fn locked(buffer: &Entity<Buffer>, cx: &App) -> bool {
    cx.try_global::<Drafting>()
        .is_some_and(|drafting| drafting.0.all().contains_key(&buffer.entity_id()))
}

/// The files being drafted.
pub fn locked_files(cx: &App) -> Vec<PathBuf> {
    cx.try_global::<Drafting>()
        .map(|drafting| drafting.0.files())
        .unwrap_or_default()
}

/// Where the next text goes in `buffer`, when it is being drafted.
pub(crate) fn writing_point(buffer: &Entity<Buffer>, cx: &App) -> Option<language::Anchor> {
    let drafting = cx.try_global::<Drafting>()?;
    drafting
        .0
        .all()
        .get(&buffer.entity_id())
        .map(|drafted| drafted.point)
}

/// The completion menu put an option into `buffer`.
pub(crate) fn note_accept(buffer: EntityId, cx: &mut App) {
    if let Some(drafting) = cx.try_global::<Drafting>()
        && let Some(drafted) = drafting.0.all().get_mut(&buffer)
    {
        drafted.accepted = true;
    }
}

/// The drafted `buffer`'s file was renamed or moved.
pub fn moved(buffer: &Entity<Buffer>, file: PathBuf, cx: &mut App) {
    if let Some(drafted) = drafts(cx).all().get_mut(&buffer.entity_id()) {
        drafted.file = file;
    }
}

pub struct DraftGate {
    editor: Entity<Editor>,
    buffer: Entity<Buffer>,
    /// Where the next text goes. Right-biased: it belongs to the character
    /// after it, so text typed there lands before it.
    point: language::Anchor,
    written: String,
    /// The composition's text as last marked: not the writer's until it is
    /// committed.
    composing: String,
    /// Writes that were undone because they would have changed other text.
    reverted: usize,
    /// The file may not be edited just now (a read-only role, a repair).
    held: bool,
    /// When the mouse button last went down, to tell a drag held long enough
    /// to pick text up from one that selects.
    pressed: Instant,
}

impl DraftGate {
    /// Lock `editor` and start writing at its caret.
    pub fn new(
        editor: Entity<Editor>,
        buffer: Entity<Buffer>,
        file: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        editor.update(cx, |editor, cx| {
            editor.unmark_text(window, cx);
            let text = editor.buffer().read(cx).snapshot(cx);
            let head = editor.selections.newest_anchor().head();
            let head = multi_buffer::ToPoint::to_point(&head, &text);
            editor.change_selections(SelectionEffects::default(), window, cx, |selections| {
                selections.select_ranges([head..head])
            });
            editor.set_use_autoclose(false);
            editor.set_autoindent(false);
            editor.set_read_only(true);
        });
        let id = buffer.entity_id();
        buffer.update(cx, |buffer, _| {
            buffer.finalize_last_transaction();
        });
        let text = buffer.read(cx).snapshot();
        let point = text.anchor_after(caret_offset(&editor, &text, cx));
        drafts(cx).all().insert(
            id,
            Drafted {
                file,
                point,
                accepted: false,
            },
        );
        // A tab closed mid-draft drops the gate without finishing.
        cx.on_release(move |_, cx| {
            drafts(cx).all().remove(&id);
        })
        .detach();
        Self {
            point,
            editor,
            buffer,
            written: String::new(),
            composing: String::new(),
            reverted: 0,
            held: false,
            pressed: Instant::now(),
        }
    }

    /// Give the editor back as it was; the session's text is its own undo
    /// step or steps, apart from what comes after.
    pub fn finish(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.unmark_text(window, cx);
        let id = self.buffer.entity_id();
        drafts(cx).all().remove(&id);
        let held = self.held;
        self.editor.update(cx, |editor, _| {
            editor.set_read_only(held);
            editor.set_use_autoclose(true);
            editor.set_autoindent(true);
        });
        self.buffer.update(cx, |buffer, _| {
            buffer.finalize_last_transaction();
        });
    }

    pub fn buffer(&self) -> &Entity<Buffer> {
        &self.buffer
    }

    /// The writer's own committed text, in the order it was written.
    pub fn written(&self) -> &str {
        &self.written
    }

    pub fn reverted(&self) -> usize {
        self.reverted
    }

    pub fn set_held(&mut self, held: bool) {
        self.held = held;
    }

    /// The Visual page's writing: `text`, in place of `replaced` (the letter a
    /// held key's accent takes over, else nothing) just before the writing
    /// point, written with the editor unlocked. The hidden editor may be in
    /// Vim's normal mode, which the page knows nothing of.
    pub fn write_from_page(
        &mut self,
        text: &str,
        replaced: &str,
        join: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.unmark_text(window, cx);
        if !replaced.is_empty()
            && (replaced.chars().count() != 1 || !self.written.ends_with(replaced))
        {
            return false;
        }
        let point = self.point(cx);
        let range = point.saturating_sub(replaced.len())..point;
        let now = self.buffer.read(cx).snapshot();
        if !now
            .text_for_range(range.clone())
            .flat_map(str::bytes)
            .eq(replaced.bytes())
        {
            return false;
        }
        if !join {
            self.buffer.update(cx, |buffer, _| {
                buffer.finalize_last_transaction();
            });
        }
        self.place_caret(point, window, cx);
        let at = multi_buffer::MultiBufferOffset(range.start)
            ..multi_buffer::MultiBufferOffset(range.end);
        let kept = self.write(range, window, cx, |editor, window, cx| {
            editor.transact(window, cx, |editor, _, cx| editor.edit([(at, text)], cx));
        });
        if kept {
            if !replaced.is_empty() {
                self.written.pop();
            }
            self.written.push_str(text);
        }
        kept
    }

    /// The writing point, as a buffer offset.
    pub fn point(&self, cx: &gpui::App) -> usize {
        language::ToOffset::to_offset(&self.point, &self.buffer.read(cx).snapshot())
    }

    pub fn composing(&self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.marked(window, cx).is_some()
    }

    /// Put the caret back at the writing point.
    pub fn return_to_point(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let offset = self.point(cx);
        self.place_caret(offset, window, cx);
    }

    /// A line break with the current line's indentation, which the editor's
    /// own newline, locked, cannot write.
    pub fn newline(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.buffer.read(cx).snapshot();
        let point = text.offset_to_point(self.point(cx));
        let start = language::ToOffset::to_offset(&language::Point::new(point.row, 0), &text);
        let indent: String = text
            .text_for_range(start..start + point.column as usize)
            .flat_map(str::chars)
            .take_while(|c| matches!(c, ' ' | '\t'))
            .collect();
        self.insert(&format!("\n{indent}"), window, cx);
    }

    /// Text from somewhere other than the input method: a paste or Enter.
    pub fn insert(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        // A pending composition is committed first, or the text would replace it.
        self.unmark_text(window, cx);
        self.replace_text_in_range(None, text, window, cx);
    }

    /// Accept the completion menu's row `item_ix`, or the selected one.
    pub fn accept_completion(
        &mut self,
        item_ix: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_accept(window, cx) {
            return;
        }
        let before = self.before_accept(cx);
        self.editor.update(cx, |editor, cx| {
            editor.set_read_only(false);
            if let Some(task) =
                editor.confirm_completion(&ConfirmCompletion { item_ix }, window, cx)
            {
                task.detach();
            }
            editor.set_read_only(true);
        });
        self.after_accept(before, cx);
    }

    /// A click on a menu row accepts inside the editor, out of the gate's
    /// reach, so the editor is unlocked from the button's release until that
    /// event has been handled.
    fn open_for_menu_click(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_accept(window, cx) {
            return;
        }
        let before = self.before_accept(cx);
        self.editor
            .update(cx, |editor, _| editor.set_read_only(false));
        cx.defer_in(window, move |gate, _, cx| {
            gate.editor
                .update(cx, |editor, _| editor.set_read_only(true));
            gate.after_accept(before, cx);
        });
    }

    fn can_accept(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        !self.held
            && self.editor.read(cx).has_visible_completions_menu()
            && self.takes_input(window, cx)
            && self.settle(window, cx).is_none()
    }

    fn before_accept(&mut self, cx: &mut Context<Self>) -> BufferSnapshot {
        self.buffer.update(cx, |buffer, _| {
            buffer.finalize_last_transaction();
        });
        self.take_accepted(cx);
        self.buffer.read(cx).snapshot()
    }

    fn take_accepted(&self, cx: &mut Context<Self>) -> bool {
        drafts(cx)
            .all()
            .get_mut(&self.buffer.entity_id())
            .is_some_and(|drafted| std::mem::take(&mut drafted.accepted))
    }

    /// Count what an accept added, unless it had to be undone. A release that
    /// hit no menu row accepted nothing, and what else it did is left alone.
    fn after_accept(&mut self, before: BufferSnapshot, cx: &mut Context<Self>) {
        if !self.take_accepted(cx) {
            return;
        }
        let at = language::ToOffset::to_offset(&self.point, &before);
        if !self.keep_surroundings(&before, at..at, cx) {
            return;
        }
        let after = self.buffer.read(cx).snapshot();
        let added = after.len() - before.len();
        self.written.extend(after.text_for_range(at..at + added));
        self.buffer.update(cx, |buffer, _| {
            buffer.finalize_last_transaction();
        });
    }

    /// Undo the last edit if the buffer differs from `before` anywhere outside
    /// `replaceable`.
    fn keep_surroundings(
        &mut self,
        before: &BufferSnapshot,
        replaceable: Range<usize>,
        cx: &mut Context<Self>,
    ) -> bool {
        let after = self.buffer.read(cx).snapshot();
        let kept = surroundings_kept(before, &after, replaceable);
        if !kept {
            self.buffer.update(cx, |buffer, cx| {
                buffer.finalize_last_transaction();
                buffer.undo(cx);
            });
            self.reverted += 1;
        }
        cx.notify();
        kept
    }

    fn marked(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<Range<usize>> {
        self.editor
            .update(cx, |editor, cx| editor.marked_text_range(window, cx))
    }

    /// Whether the editor would take typing at all; Vim's normal mode does not.
    pub fn takes_input(&self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.editor.update(cx, |editor, cx| {
            editor.selected_text_range(false, window, cx).is_some()
        })
    }

    /// A composition the editor ended on its own (a click, a lost focus) stays
    /// in the file, so it counts as written.
    fn settle(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Range<usize>> {
        let marked = self.marked(window, cx);
        if marked.is_none() {
            self.written.push_str(&std::mem::take(&mut self.composing));
        }
        marked
    }

    fn place_caret(&mut self, offset: usize, window: &mut Window, cx: &mut Context<Self>) {
        let point = self.buffer.read(cx).snapshot().offset_to_point(offset);
        self.editor.update(cx, |editor, cx| {
            editor.change_selections(SelectionEffects::default(), window, cx, |selections| {
                selections.select_ranges([point..point])
            });
        });
    }

    /// Run `edit` unlocked, then undo it if it changed anything outside
    /// `replaceable`, a byte range of the buffer as it is now.
    fn write(
        &mut self,
        replaceable: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
        edit: impl FnOnce(&mut Editor, &mut Window, &mut Context<Editor>),
    ) -> bool {
        if self.held {
            return false;
        }
        let before = self.buffer.read(cx).snapshot();
        self.editor.update(cx, |editor, cx| {
            editor.set_read_only(false);
            edit(editor, window, cx);
            editor.set_read_only(true);
        });
        self.keep_surroundings(&before, replaceable, cx)
    }

    /// The bytes a composition covers, or the empty range at the writing point.
    fn composition(&self, marked: Option<&Range<usize>>, cx: &gpui::App) -> Range<usize> {
        match marked {
            Some(marked) => {
                let text = self.buffer.read(cx).snapshot();
                from_utf16(&text, marked.start)..from_utf16(&text, marked.end)
            }
            None => {
                let point = self.point(cx);
                point..point
            }
        }
    }
}

impl EntityInputHandler for DraftGate {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        self.editor.update(cx, |editor, cx| {
            editor.text_for_range(range, adjusted, window, cx)
        })
    }

    fn selected_text_range(
        &mut self,
        ignore_disabled_input: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        self.editor.update(cx, |editor, cx| {
            editor.selected_text_range(ignore_disabled_input, window, cx)
        })
    }

    fn marked_text_range(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.marked(window, cx)
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editor
            .update(cx, |editor, cx| editor.unmark_text(window, cx));
        self.written.push_str(&std::mem::take(&mut self.composing));
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Vim's normal mode reads keys as commands; the editor stays locked.
        if !self.takes_input(window, cx) {
            return;
        }
        let new_text = new_text.replace("\r\n", "\n").replace('\r', "\n");
        let marked = self.settle(window, cx);
        let mut replaceable = self.composition(marked.as_ref(), cx);
        let mut accent = None;
        if marked.is_none() {
            let text = self.buffer.read(cx).snapshot();
            // macOS replaces the letter just typed when a held key picks an
            // accented one; no other replacement of written text is taken.
            if let Some(range) = range.filter(|range| !range.is_empty()) {
                let point = replaceable.start;
                let range = from_utf16(&text, range.start)..from_utf16(&text, range.end);
                let selected = self.editor.update(cx, |editor, cx| {
                    editor.selected_text_range(false, window, cx)
                });
                let is_selection = selected.is_some_and(|selection| {
                    let selected = selection.range;
                    (from_utf16(&text, selected.start)..from_utf16(&text, selected.end)) == range
                });
                let last = self.written.chars().last();
                if last.is_some_and(|last| {
                    is_accent(last, &new_text)
                        && range.end == point
                        && range.len() == last.len_utf8()
                        && text.text_for_range(range.clone()).collect::<String>()
                            == last.to_string()
                }) {
                    accent = Some(range.clone());
                    replaceable = range;
                } else if !is_selection {
                    return;
                }
            }
            self.buffer.update(cx, |buffer, _| {
                buffer.finalize_last_transaction();
            });
            self.place_caret(replaceable.end, window, cx);
            if let Some(range) = &accent {
                let (start, end) = {
                    let text = self.buffer.read(cx).snapshot();
                    (
                        text.offset_to_point(range.start),
                        text.offset_to_point(range.end),
                    )
                };
                self.editor.update(cx, |editor, cx| {
                    editor.change_selections(
                        SelectionEffects::default(),
                        window,
                        cx,
                        |selections| selections.select_ranges([start..end]),
                    );
                });
            }
        }
        let kept = self.write(replaceable, window, cx, |editor, window, cx| {
            editor.replace_text_in_range(None, &new_text, window, cx)
        });
        self.composing.clear();
        if kept {
            if accent.is_some() {
                self.written.pop();
            }
            self.written.push_str(&new_text);
            if marked.is_none() {
                self.buffer.update(cx, |buffer, _| {
                    buffer.finalize_last_transaction();
                });
            }
        }
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        new_text: &str,
        new_selected_range: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.takes_input(window, cx) {
            return;
        }
        let marked = self.settle(window, cx);
        let replaceable = self.composition(marked.as_ref(), cx);
        match (&marked, &range) {
            // Within a composition the range counts from its start, and must
            // stay inside it.
            (Some(marked), Some(range)) if range.end > marked.len() => return,
            (Some(_), _) => {}
            (None, range) => {
                if range.as_ref().is_some_and(|range| !range.is_empty()) {
                    return;
                }
                self.buffer.update(cx, |buffer, _| {
                    buffer.finalize_last_transaction();
                });
                self.place_caret(replaceable.start, window, cx);
            }
        }
        let range = marked.and(range);
        let kept = self.write(replaceable, window, cx, |editor, window, cx| {
            editor.replace_and_mark_text_in_range(range, new_text, new_selected_range, window, cx)
        });
        if kept {
            self.composing = new_text.to_owned();
        }
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        element_bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        self.editor.update(cx, |editor, cx| {
            editor.bounds_for_range(range, element_bounds, window, cx)
        })
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<usize> {
        self.editor.update(cx, |editor, cx| {
            editor.character_index_for_point(point, window, cx)
        })
    }

    fn accepts_text_input(&self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.editor
            .update(cx, |editor, cx| editor.accepts_text_input(window, cx))
    }

    fn text_input_configuration(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> TextInputConfiguration {
        self.editor
            .update(cx, |editor, cx| editor.text_input_configuration(window, cx))
    }
}

/// What a page's edit wrote while drafting: `source` must be `base` with text
/// put in at `at` (a UTF-16 offset of `base`), in place of `replaced` just
/// before it, so that everything before stays at the start and everything after
/// at the end. `None` for any other change.
pub fn page_insertion<'a>(
    base: &str,
    source: &'a str,
    at: usize,
    replaced: &str,
) -> Option<&'a str> {
    let mut units = 0;
    let end = base
        .char_indices()
        .map(|(index, c)| (index, c.len_utf16()))
        .chain([(base.len(), 0)])
        .find_map(|(index, width)| {
            let found = (units >= at).then_some((index, units));
            units += width;
            found
        })
        .filter(|(_, units)| *units == at)?
        .0;
    let before = base[..end].strip_suffix(replaced)?;
    let written = source.strip_prefix(before)?.strip_suffix(&base[end..])?;
    let mut replaced = replaced.chars();
    match (replaced.next(), replaced.next()) {
        (None, _) => Some(written),
        (Some(letter), None) => is_accent(letter, written).then_some(written),
        _ => None,
    }
}

/// Whether `with` is `letter` with what macOS's press-and-hold puts on it, the
/// one replacement of written text a draft takes (`draft-gate.ts` holds the
/// same rule for the Visual page).
fn is_accent(letter: char, with: &str) -> bool {
    let mut composed = with.nfc();
    let (Some(accented), None) = (composed.next(), composed.next()) else {
        return false;
    };
    letter.is_ascii_alphabetic()
        && accented != letter
        && (std::iter::once(accented).nfd().next() == Some(letter)
            || matches!(
                (letter, accented),
                ('a', 'æ')
                    | ('A', 'Æ')
                    | ('o', 'œ' | 'ø')
                    | ('O', 'Œ' | 'Ø')
                    | ('s', 'ß' | 'ẞ')
                    | ('S', 'ẞ')
                    | ('l', 'ł')
                    | ('L', 'Ł')
            ))
}

/// Painted after the editor, over the same bounds, so these are the handlers
/// the frame keeps: the gate takes the platform's text input, and a press held
/// on selected text never becomes a drag, which would move it past read-only.
/// The press itself and a quick drag are left alone: menus and buttons over
/// the text act on the selection, and a quick drag selects anew. A release
/// while the completion menu is open may be a click on one of its rows.
pub(crate) fn paint(
    gate: Entity<DraftGate>,
    focus: &FocusHandle,
    bounds: Bounds<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let editor = gate.read(cx).editor.clone();
    window.handle_input(focus, ElementInputHandler::new(bounds, gate.clone()), cx);
    let pressed = gate.clone();
    window.on_mouse_event(move |event: &MouseDownEvent, phase, _, cx| {
        if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
            pressed.update(cx, |gate, _| gate.pressed = Instant::now());
        }
    });
    let released = gate.clone();
    window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
        if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
            released.update(cx, |gate, cx| gate.open_for_menu_click(window, cx));
        }
    });
    // Capture runs before the editor's own move handler starts the drag, which
    // it does only once the press is as old as the drag delay.
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
        if phase != DispatchPhase::Capture || event.pressed_button != Some(MouseButton::Left) {
            return;
        }
        let delay = EditorSettings::get_global(cx).drag_and_drop_selection.delay;
        if gate.read(cx).pressed.elapsed() >= Duration::from_millis(delay.0) {
            editor.update(cx, |editor, _| editor.clear_selection_drag_state());
        }
    });
}

fn caret_offset(editor: &Entity<Editor>, text: &BufferSnapshot, cx: &mut gpui::App) -> usize {
    let editor = editor.read(cx);
    let multi = editor.buffer().read(cx).snapshot(cx);
    let head = multi_buffer::ToOffset::to_offset(&editor.selections.newest_anchor().head(), &multi);
    head.0.min(text.len())
}

fn from_utf16(text: &BufferSnapshot, offset: usize) -> usize {
    text.as_rope()
        .offset_utf16_to_offset(language::OffsetUtf16(offset))
}

/// Whether `after` is `before` with only the bytes in `replaced` changed.
fn surroundings_kept(
    before: &BufferSnapshot,
    after: &BufferSnapshot,
    replaced: Range<usize>,
) -> bool {
    let tail = before.len() - replaced.end;
    if after.len() < replaced.start + tail {
        return false;
    }
    let same = |a: Range<usize>, b: Range<usize>| {
        before
            .text_for_range(a)
            .flat_map(str::bytes)
            .eq(after.text_for_range(b).flat_map(str::bytes))
    };
    same(0..replaced.start, 0..replaced.start)
        && same(replaced.end..before.len(), after.len() - tail..after.len())
}

#[cfg(test)]
mod tests {
    use super::page_insertion;

    /// LATT-997 spec 21: the owner takes a page's new source only when it
    /// starts with the text before the writing point and ends with the text
    /// after it. Every edit of a small text, at every point, against the rule
    /// worked out on characters.
    #[test]
    fn a_page_edit_is_taken_only_as_an_insertion_at_the_writing_point() {
        let base: Vec<char> = "a中a😀a".chars().collect();
        let text = |chars: &[char]| chars.iter().collect::<String>();
        for point in 0..=base.len() {
            let at: usize = base[..point].iter().map(|c| c.len_utf16()).sum();
            for from in 0..=base.len() {
                for to in from..=base.len() {
                    for insert in ["", "a", "中", "😀a"] {
                        let source =
                            format!("{}{insert}{}", text(&base[..from]), text(&base[to..]));
                        let taken = page_insertion(&text(&base), &source, at, "");
                        let expected = source.starts_with(&text(&base[..point]))
                            && source[text(&base[..point]).len()..]
                                .ends_with(&text(&base[point..]));
                        assert_eq!(taken.is_some(), expected, "{point} {from}..{to} {insert}");
                        if let Some(taken) = taken {
                            let rebuilt =
                                format!("{}{taken}{}", text(&base[..point]), text(&base[point..]));
                            assert_eq!(rebuilt, source);
                        }
                    }
                }
            }
        }
        // Spec 14: a held key swaps the letter just typed for an accented one.
        assert_eq!(page_insertion("cafe.", "café.", 4, "e"), Some("é"));
        assert_eq!(page_insertion("cafe.", "café.", 4, "f"), None);
        // Any other letter in its place is not that.
        assert_eq!(page_insertion("cafe.", "cafx.", 4, "e"), None);
        assert_eq!(page_insertion("cafe.", "caf.", 4, "e"), None);
        assert_eq!(page_insertion("os", "oß", 2, "s"), Some("ß"));
        // Inside an emoji's two UTF-16 units is no place in the text.
        assert_eq!(page_insertion("😀", "x😀", 1, ""), None);
    }
}
