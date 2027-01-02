//! The question the app asks before something it cannot undo, as the Tauri
//! app's `confirmAction` asks it: a dialog card over the scrim with Cancel
//! first and the answer last, the answer drawn as danger when it destroys.
//! One question at a time; the shell draws it ([`ConfirmHost`]).

use std::{
    cell::Cell,
    future::Future,
    path::{Path, PathBuf},
    rc::Rc,
};

use futures::channel::oneshot;
use lattice_core::export;

use gpui::{
    App, AppContext as _, Context, Entity, FocusHandle, Global, InteractiveElement as _,
    IntoElement, KeyDownEvent, ParentElement as _, Render, ScrollHandle, SharedString, Styled as _,
    Window, div, point, px,
};
use lattice_i18n::{t, tc};
use lattice_ui::{
    ActiveLattice as _, Icon, TextRole, TextRoleStyle as _,
    components::{Button, DialogCard, LayerPlacement, ModalLayer},
};

type Answer = Rc<dyn Fn(&mut Window, &mut App)>;
type Dismissal = Box<dyn FnOnce(&mut App)>;

/// Over the window's deferred overlays (the palette and Settings, at 10, in
/// `shell/layers.rs`), which a question can be asked from (Settings ›
/// Plugins and Overleaf ask theirs there), and under the notices (50).
/// Priority orders the paint only: hit-testing follows nesting first, so
/// the shell draws this host inside a deferred layer of its own, as deep as
/// the dialogs it is asked from (`Shell::window_overlays`).
const PRIORITY: usize = 20;

pub struct Confirm {
    title: SharedString,
    body: Option<SharedString>,
    /// Bullets under the body (`ul`), as a plugin's permissions are listed.
    list: Vec<SharedString>,
    confirm_label: SharedString,
    /// The other answer's words, when not "Cancel": a question whose two
    /// answers both act names what each does.
    cancel_label: Option<SharedString>,
    destructive: bool,
    on_confirm: Answer,
    /// Extra ghost actions rendered between Cancel and alternative/confirm
    /// (for multi-choice conflict resolution).
    extra_actions: Vec<(SharedString, Answer)>,
    /// A second answer between Cancel and the first, as the Tauri app's
    /// `chooseAction` offers one ("Keep citations" beside "Remove citations
    /// too").
    alternative: Option<(SharedString, Answer)>,
    /// The question went unanswered: Cancel, a click outside, Escape, or
    /// another question asked over it.
    on_cancel: Option<Dismissal>,
    /// Another question asked over this one, when that is not to count as
    /// unanswered: a question the writer never saw go keeps waiting.
    on_replaced: Option<Dismissal>,
    /// A line of text the writer edits in the card; the answer reads it from
    /// the entity the caller holds, and the keyboard starts in it.
    input: Option<Entity<gpui_kit::component::input::InputState>>,
}

impl Confirm {
    pub fn new(title: impl Into<SharedString>) -> Self {
        Self {
            title: title.into(),
            body: None,
            list: Vec::new(),
            confirm_label: tc!("dialog button", "OK").into(),
            cancel_label: None,
            destructive: false,
            on_confirm: Rc::new(|_, _| {}),
            extra_actions: Vec::new(),
            alternative: None,
            on_cancel: None,
            on_replaced: None,
            input: None,
        }
    }

    /// Ask for a line of text in the card, under the body.
    pub fn input(mut self, input: Entity<gpui_kit::component::input::InputState>) -> Self {
        self.input = Some(input);
        self
    }

    pub fn body(mut self, body: impl Into<SharedString>) -> Self {
        self.body = Some(body.into());
        self
    }

    pub fn list(mut self, lines: impl IntoIterator<Item = impl Into<SharedString>>) -> Self {
        self.list = lines.into_iter().map(Into::into).collect();
        self
    }

    pub fn confirm_label(mut self, label: impl Into<SharedString>) -> Self {
        self.confirm_label = label.into();
        self
    }

    pub fn cancel_label(mut self, label: impl Into<SharedString>) -> Self {
        self.cancel_label = Some(label.into());
        self
    }

    pub fn destructive(mut self) -> Self {
        self.destructive = true;
        self
    }

    pub fn on_confirm(mut self, answer: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_confirm = Rc::new(answer);
        self
    }

    /// Offer an additional action between Cancel and the primary answer.
    pub fn extra_action(
        mut self,
        label: impl Into<SharedString>,
        answer: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        self.extra_actions.push((label.into(), Rc::new(answer)));
        self
    }

    /// Offer a second answer, drawn as the first is (danger when the
    /// question destroys).
    pub fn alternative(
        mut self,
        label: impl Into<SharedString>,
        answer: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        self.alternative = Some((label.into(), Rc::new(answer)));
        self
    }

    /// What to do when the question goes unanswered; an island's page waits
    /// for one answer or the other.
    pub fn on_cancel(mut self, cancel: impl FnOnce(&mut App) + 'static) -> Self {
        self.on_cancel = Some(Box::new(cancel));
        self
    }

    /// What to do when another question is asked over this one, instead of
    /// `on_cancel`.
    pub fn on_replaced(mut self, replaced: impl FnOnce(&mut App) + 'static) -> Self {
        self.on_replaced = Some(Box::new(replaced));
        self
    }
}

/// Ask before a save to `chosen` replaces a file the save panel did not ask
/// about (`export::unasked_replacement`); true at once when there is none.
/// A destination `kind` refuses is left for the save itself to report.
pub fn replacement(chosen: &Path, kind: &str, cx: &mut App) -> impl Future<Output = bool> + use<> {
    ask_to_replace(export::unasked_replacement(chosen, kind).ok().flatten(), cx)
}

/// Where a file saved to `chosen` is written: a name typed without an
/// extension gains `extension`, which the macOS save panel does not add.
/// `None` when a file is already there under that name, which the panel
/// never asked about, and the writer keeps it.
pub fn save_destination(
    chosen: PathBuf,
    extension: &str,
    cx: &mut App,
) -> impl Future<Output = Option<PathBuf>> + use<> {
    let destination = match chosen.extension() {
        Some(_) => chosen.clone(),
        None => chosen.with_extension(extension),
    };
    // A link that leads nowhere is still written through.
    let taken = (destination != chosen && destination.symlink_metadata().is_ok())
        .then(|| destination.clone());
    let replace = ask_to_replace(taken, cx);
    async move { replace.await.then_some(destination) }
}

/// Ask whether the file at `taken` may be replaced; true at once for `None`.
fn ask_to_replace(taken: Option<PathBuf>, cx: &mut App) -> impl Future<Output = bool> + use<> {
    let (answer, answered) = oneshot::channel();
    let answer = Rc::new(Cell::new(Some(answer)));
    let send = move |replace: bool| {
        if let Some(answer) = answer.take() {
            answer.send(replace).ok();
        }
    };
    match taken {
        Some(taken) => {
            let name = taken
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            let cancel = send.clone();
            let question = Confirm::new(t!("Replace “{name}”?", name = name))
                .body(t!("A file with this name is already in that folder."))
                .confirm_label(t!("Replace"))
                .destructive()
                .on_confirm(move |_, _| send(true))
                .on_cancel(move |_| cancel(false));
            ask(question, cx);
        }
        None => send(true),
    }
    async move { answered.await.unwrap_or(false) }
}

pub struct ConfirmHost {
    pending: Option<Confirm>,
    /// Bumped per question, so each one's dialog enters afresh.
    serial: usize,
    /// The dialog's own focus, where it starts: Return there answers as
    /// Cancel does, as the Tauri app's dialog starts on Cancel
    /// (`confirm-action-dialog.tsx`).
    focus: FocusHandle,
    /// Scroll state for a long confirmation body, reset for each question.
    body_scroll: ScrollHandle,
}

struct ConfirmCenter(Entity<ConfirmHost>);

impl Global for ConfirmCenter {}

/// Make the host every `ask` reaches, and return it for the shell to draw.
pub fn install(cx: &mut App) -> Entity<ConfirmHost> {
    if let Some(center) = cx.try_global::<ConfirmCenter>() {
        return center.0.clone();
    }
    let host = cx.new(|cx| ConfirmHost {
        pending: None,
        serial: 0,
        focus: cx.focus_handle(),
        body_scroll: ScrollHandle::new(),
    });
    cx.set_global(ConfirmCenter(host.clone()));
    host
}

/// Answer the open question as a click on its answer does (Return in a
/// field the question holds).
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
pub fn accept_open(window: &mut Window, cx: &mut App) {
    let host = install(cx);
    host.update(cx, |host, cx| host.accept(window, cx));
}

/// A question is open: a caller the writer didn't prompt waits rather than
/// ask over it.
pub fn is_pending(cx: &App) -> bool {
    cx.try_global::<ConfirmCenter>()
        .is_some_and(|center| center.0.read(cx).pending.is_some())
}

pub fn ask(question: Confirm, cx: &mut App) {
    let host = install(cx);
    let replaced = host.update(cx, |host, cx| {
        host.serial += 1;
        host.body_scroll.set_offset(point(px(0.), px(0.)));
        cx.notify();
        host.pending.replace(question)
    });
    if let Some(cancel) = replaced.and_then(|question| question.on_replaced.or(question.on_cancel))
    {
        cx.defer(cancel);
    }
}

impl ConfirmHost {
    /// The question goes unanswered, if it is still the one asked as
    /// `serial`: a dialog's exit runs its answer after the exit animation,
    /// and a question asked meanwhile must not be the one it closes.
    fn close_asked(&mut self, serial: usize, cx: &mut Context<Self>) {
        if self.serial == serial {
            self.close(cx);
        }
    }

    /// The question goes unanswered.
    fn close(&mut self, cx: &mut Context<Self>) {
        let cancel = self.pending.take().and_then(|question| question.on_cancel);
        cx.notify();
        if let Some(cancel) = cancel {
            cx.defer(cancel);
        }
    }

    /// Answer the open question as a click on its answer would, for a
    /// scenario.
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    pub fn accept(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(question) = self.pending.take() else {
            return false;
        };
        cx.notify();
        (question.on_confirm)(window, cx);
        true
    }

    /// Answer the open question with its second answer, for a scenario.
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    pub fn choose_alternative(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(answer) = self
            .pending
            .as_ref()
            .and_then(|question| question.alternative.as_ref())
            .map(|(_, answer)| answer.clone())
        else {
            return false;
        };
        self.pending = None;
        cx.notify();
        answer(window, cx);
        true
    }

    /// Whether a question is up.
    pub fn is_open(&self) -> bool {
        self.pending.is_some()
    }

    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    pub fn question(&self) -> Option<SharedString> {
        self.pending.as_ref().map(|question| question.title.clone())
    }

    /// The open question's body, for a scenario.
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn question_list(&self) -> Vec<SharedString> {
        self.pending
            .as_ref()
            .map(|question| question.list.clone())
            .unwrap_or_default()
    }

    pub fn question_body(&self) -> Option<SharedString> {
        self.pending
            .as_ref()
            .and_then(|question| question.body.clone())
    }

    /// The open question's text field, for a scenario that types into it.
    #[cfg(target_os = "macos")]
    pub fn question_input(&self) -> Option<Entity<gpui_kit::component::input::InputState>> {
        self.pending
            .as_ref()
            .and_then(|question| question.input.clone())
    }

    /// Leave the open question unanswered, as Cancel would, for a scenario.
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    pub fn dismiss(&mut self, cx: &mut Context<Self>) {
        self.close(cx);
    }

    /// Vertical scroll offset of the open dialog's body, for a scenario.
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    pub fn body_scroll_offset(&self) -> f32 {
        f32::from(self.body_scroll.offset().y)
    }

    /// Maximum vertical scroll extent of the open dialog's body, for a scenario.
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    pub fn body_max_scroll(&self) -> f32 {
        f32::from(self.body_scroll.max_offset().y)
    }
}

impl Render for ConfirmHost {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(question) = &self.pending else {
            return div().into_any_element();
        };
        let palette = cx.palette().clone();
        let serial = self.serial;
        let answer = question.on_confirm.clone();
        let mut confirm = Button::new(
            ("confirm-answer", self.serial),
            question.confirm_label.clone(),
        )
        // Each answer plays the dialog's exit before it runs, as the
        // app's dialog leaves (`ModalLayer::closing`).
        .parity("confirm/answer")
        .on_click(ModalLayer::closing(
            ("confirm", self.serial),
            cx,
            move |this, window, cx| {
                if this.serial != serial || this.pending.is_none() {
                    return;
                }
                // Answered: the question goes without its cancel.
                this.pending = None;
                cx.notify();
                answer(window, cx);
            },
        ));
        confirm = if question.destructive {
            confirm.danger()
        } else {
            confirm.primary()
        };
        let mut card = DialogCard::new(question.title.clone())
            .track_body_scroll(&self.body_scroll)
            .body_parity("confirm/body");
        if question.destructive {
            card = card.mark(Icon("icons/trash.svg"), palette.danger, palette.danger_soft);
        }
        if let Some(body) = &question.body {
            card = card.body(body.clone());
        }
        if let Some(input) = &question.input {
            card = card.field(lattice_ui::components::Field::new(input));
        }
        if !question.list.is_empty() {
            // `.plugin-permissions`: the body's face in the primary ink,
            // each line after its bullet, 16px in and 2px apart.
            card = card.field(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .text_role(TextRole::Body, cx)
                    .text_color(palette.text)
                    .children(question.list.iter().map(|line| {
                        div()
                            .flex()
                            .child(div().flex_none().w(px(16.)).child("•"))
                            .child(div().flex_1().min_w_0().child(line.clone()))
                    })),
            );
        }
        let mut card = card.action(
            Button::new(
                ("confirm-cancel", self.serial),
                question
                    .cancel_label
                    .clone()
                    .unwrap_or_else(|| t!("Cancel").into()),
            )
            .ghost()
            .parity("confirm/cancel")
            .on_click(ModalLayer::closing(
                ("confirm", self.serial),
                cx,
                move |this, _, cx| this.close_asked(serial, cx),
            )),
        );
        for (idx, (label, answer)) in question.extra_actions.iter().cloned().enumerate() {
            let button = Button::new(
                (
                    "confirm-extra",
                    self.serial.saturating_mul(16).saturating_add(idx),
                ),
                label,
            )
            .ghost()
            .on_click(ModalLayer::closing(
                ("confirm", self.serial),
                cx,
                move |this, window, cx| {
                    if this.serial != serial || this.pending.is_none() {
                        return;
                    }
                    this.pending = None;
                    cx.notify();
                    answer(window, cx);
                },
            ));
            card = card.action(button);
        }
        if let Some((label, answer)) = question.alternative.clone() {
            let button = Button::new(("confirm-alternative", self.serial), label).on_click(
                ModalLayer::closing(("confirm", self.serial), cx, move |this, window, cx| {
                    if this.serial != serial || this.pending.is_none() {
                        return;
                    }
                    this.pending = None;
                    cx.notify();
                    answer(window, cx);
                }),
            );
            card = card.action(if question.destructive {
                button.danger()
            } else {
                button.primary()
            });
        }
        let card = card.action(confirm);
        let keys = div()
            .id(("confirm-keys", self.serial))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                // A focused button takes its own Return (a keyboard click).
                if event.keystroke.key != "enter" || !this.focus.is_focused(window) {
                    return;
                }
                cx.stop_propagation();
                let view = cx.entity().downgrade();
                let serial = this.serial;
                ModalLayer::leave(("confirm", serial), window, cx, move |_, cx| {
                    view.update(cx, |this, cx| this.close_asked(serial, cx))
                        .ok();
                });
            }))
            .child(card);
        let view = cx.entity().downgrade();
        ModalLayer::new(
            ("confirm", self.serial),
            LayerPlacement::Center,
            keys,
            move |_, cx| {
                view.update(cx, |this, cx| this.close_asked(serial, cx))
                    .ok();
            },
        )
        .initial_focus(
            self.pending
                .as_ref()
                .and_then(|question| question.input.as_ref())
                .map(|input| gpui::Focusable::focus_handle(input.read(cx), cx))
                .unwrap_or_else(|| self.focus.clone()),
        )
        .priority(PRIORITY)
        .into_any_element()
    }
}

#[cfg(all(test, feature = "offscreen-shots"))]
mod tests {
    use super::*;
    use gpui::TestAppContext;

    #[gpui::test]
    async fn only_a_file_under_the_finished_name_is_asked_about(cx: &mut TestAppContext) {
        let folder = tempfile::tempdir().expect("a folder");
        std::fs::write(folder.path().join("notes.txt"), "kept").expect("a file");

        let fresh = cx.update(|cx| replacement(&folder.path().join("fresh"), "text", cx));
        assert!(!cx.update(|cx| is_pending(cx)));
        assert!(fresh.await);

        let taken = cx.update(|cx| replacement(&folder.path().join("notes"), "text", cx));
        assert!(cx.update(|cx| is_pending(cx)));
        // A question asked over it leaves it unanswered, which keeps the file.
        cx.update(|cx| ask(Confirm::new("Another"), cx));
        assert!(!taken.await);
    }

    #[gpui::test]
    async fn a_name_typed_without_an_extension_is_finished_before_it_is_written(
        cx: &mut TestAppContext,
    ) {
        let folder = tempfile::tempdir().expect("a folder");
        let finished = folder.path().join("paper.pdf");
        std::fs::write(&finished, "kept").expect("a file");
        let save = |name: &str| {
            let chosen = folder.path().join(name);
            cx.update(|cx| save_destination(chosen, "pdf", cx))
        };

        let fresh = save("fresh");
        // Typed whole, so the panel asked about it itself.
        let seen = save("paper.pdf");
        assert_eq!(fresh.await, Some(folder.path().join("fresh.pdf")));
        assert_eq!(seen.await, Some(finished.clone()));
        assert!(!cx.update(|cx| is_pending(cx)));

        let kept = cx.update(|cx| save_destination(folder.path().join("paper"), "pdf", cx));
        cx.update(|cx| install(cx).update(cx, |host, cx| host.dismiss(cx)));
        assert_eq!(kept.await, None);

        let replaced = cx.update(|cx| save_destination(folder.path().join("paper"), "pdf", cx));
        let window = cx.add_empty_window();
        window.update(accept_open);
        assert_eq!(replaced.await, Some(finished));
    }
}
