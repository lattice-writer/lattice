//! Writing in the Annotations panel: a note's body edited in place, or a
//! reply to it, in a field under its card, saved or sent from the card.

use gpui::{AppContext as _, Context, Window};
use gpui_kit::component::input::{InputEvent, TextareaState};
use lattice_core::project::EditorComment;
use lattice_i18n::t;

use super::{AnnotationsPanel, Outcome, Writing, model, store};
use crate::settings::localized::LocalizedPlaceholder as _;

impl AnnotationsPanel {
    pub(super) fn start_edit(
        &mut self,
        comment: &EditorComment,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let field = cx.new(|cx| {
            TextareaState::new(window, cx)
                .localized_placeholder(|| t!("Update annotation…"), window, cx)
                .auto_grow(3, 10)
                .default_value(comment.body.clone())
        });
        field.update(cx, |field, cx| field.focus(window, cx));
        let sub = cx.subscribe(&field, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        self.writing = Some(Writing::Edit {
            id: comment.id.clone(),
            field,
            _sub: sub,
        });
        cx.notify();
    }

    pub(super) fn start_reply(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let author = self
            .root
            .as_ref()
            .and_then(|root| self.store.read(cx).get(root, &id))
            .map(|comment| model::author_display(&comment.author_name))
            .unwrap_or_default();
        let field = cx.new(|cx| {
            TextareaState::new(window, cx)
                .localized_placeholder(move || t!("Reply to {author}", author = author), window, cx)
                .auto_grow(2, 10)
        });
        field.update(cx, |field, cx| field.focus(window, cx));
        let sub = cx.subscribe(&field, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        self.writing = Some(Writing::Reply {
            id,
            field,
            _sub: sub,
        });
        cx.notify();
    }

    pub(super) fn finish_edit(&mut self, cx: &mut Context<Self>) {
        let Some(Writing::Edit { id, field, .. }) = self.writing.take() else {
            return;
        };
        let body = field.read(cx).value().trim().to_string();
        let Some(root) = self.root.clone() else {
            return;
        };
        let before = self
            .store
            .read(cx)
            .get(&root, &id)
            .map(|comment| comment.body.clone());
        if !body.is_empty() && before.as_deref() != Some(body.as_str()) {
            self.store.update(cx, |store, cx| {
                store.update(&root, &id, |comment| comment.body = body, cx)
            });
            self.answer(id, Outcome::Saved, cx);
        }
        cx.notify();
    }

    /// Type `text` into the open reply box and send it, as the writer would
    /// after a card's Reply…; whether a reply box was open.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn scripted_reply(
        &mut self,
        text: &str,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(Writing::Reply { field, .. }) = self.writing.as_ref() else {
            return false;
        };
        let field = field.clone();
        field.update(cx, |field, cx| {
            field.set_value(text.to_string(), window, cx)
        });
        self.send_reply(cx);
        true
    }

    pub(super) fn send_reply(&mut self, cx: &mut Context<Self>) {
        let Some(Writing::Reply { id, field, .. }) = self.writing.take() else {
            return;
        };
        let body = field.read(cx).value().to_string();
        let Some(root) = self.root.clone() else {
            return;
        };
        let author = store::author(&root, cx);
        let sent = self
            .store
            .update(cx, |store, cx| store.reply(&root, &id, &body, &author, cx));
        if sent {
            self.answer(id, Outcome::Replied, cx);
        }
        cx.notify();
    }
}
