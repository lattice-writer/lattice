//! The comment card a note's passage shows: the source editor's hover
//! provider for the panel's placed notes, kept open by a press on a pin.

use std::{cell::RefCell, ops::Range, rc::Rc};

use gpui::{App, AppContext as _, IntoElement as _, div};
use language::Point as BufferPoint;
use lattice_core::project::EditorComment;
use lattice_editor::hover::{HoverProvider, HoverTarget};

use super::{EditorPanel, EditorPanelEvent, Placed};
use crate::annotations::{
    AnnotationRequest,
    card::{self, CardEvent, CardReply},
};

/// The comment card over a note's passage, for every note on the text under
/// the pointer; anchored on the pointer's line, so the card hangs right over
/// it however many lines the passage takes.
#[derive(Clone)]
pub(super) struct NoteCards {
    pub(super) placed: Placed,
    pub(super) panel: gpui::WeakEntity<EditorPanel>,
    pub(super) reply: Rc<RefCell<Option<CardReply>>>,
    pub(super) painted: Rc<RefCell<Vec<card::PaintedNote>>>,
}

impl NoteCards {
    /// The card of the notes `ids`, standing over `range`; read each frame, so
    /// a reply or an edit of a note shows in the card already open.
    pub(super) fn hover_target(&self, range: Range<usize>, ids: Vec<String>) -> HoverTarget {
        let cards = self.clone();
        HoverTarget {
            range,
            id: "annotation",
            card: Rc::new(move |context, window, cx| {
                let comments: Vec<EditorComment> = cards
                    .placed
                    .borrow()
                    .iter()
                    .filter(|(_, comment)| ids.contains(&comment.id))
                    .map(|(_, comment)| comment.clone())
                    .collect();
                if comments.is_empty() {
                    return div().into_any_element();
                }
                let reply = cards
                    .reply
                    .borrow()
                    .as_ref()
                    .filter(|reply| ids.contains(&reply.id))
                    .map(|reply| (reply.id.clone(), reply.field.clone()));
                if let Some(keyboard) = &context.keyboard
                    && keyboard.take_first_focus()
                {
                    match &reply {
                        Some((_, field)) => field.update(cx, |field, cx| field.focus(window, cx)),
                        None => window.focus(&keyboard.focus, cx),
                    }
                }
                // A note on a file of a linked project can go to Overleaf.
                let parts = card::CardParts {
                    share: cards
                        .panel
                        .upgrade()
                        .is_some_and(|panel| panel.read(cx).overleaf_save().is_some()),
                    reply,
                    painted: cards.painted.clone(),
                };
                let (panel, ids) = (cards.panel.clone(), ids.clone());
                let on: card::CardAction = Rc::new(move |event, window, cx| {
                    let request = match event {
                        CardEvent::Reply(id) => {
                            panel
                                .update(cx, |panel, cx| {
                                    panel.reply_in_card(id, ids.clone(), window, cx)
                                })
                                .ok();
                            return;
                        }
                        CardEvent::Resolve(id) => AnnotationRequest::Resolve(id),
                        CardEvent::Open(id) => AnnotationRequest::Open(id),
                        CardEvent::Share(id) => AnnotationRequest::ShareToOverleaf(id),
                        CardEvent::SendToProgram(id, program) => {
                            AnnotationRequest::SendToProgram(id, program)
                        }
                        CardEvent::TakeBack(id) => AnnotationRequest::TakeBack(id),
                    };
                    panel
                        .update(cx, |panel, cx| {
                            panel
                                .lattice
                                .update(cx, |lattice, cx| lattice.dismiss_hover(cx));
                            cx.emit(EditorPanelEvent::Annotation(request));
                        })
                        .ok();
                });
                card::comment_card(&comments, on, context.max_width, &parts, cx)
            }),
        }
    }
}

impl HoverProvider for NoteCards {
    fn target(
        &self,
        text: &language::BufferSnapshot,
        offset: usize,
        _: &App,
    ) -> Option<HoverTarget> {
        let placed = self.placed.borrow();
        let hits: Vec<(Range<usize>, &EditorComment)> = placed
            .iter()
            .filter(|(range, _)| offset >= range.start && offset < range.end)
            .map(|(range, comment)| (range.clone(), comment))
            .collect();
        let from = hits.iter().map(|(range, _)| range.start).min()?.min(offset);
        let to = hits.iter().map(|(range, _)| range.end).max()?.max(offset);
        let row = text.offset_to_point(offset).row;
        let line_start = text.point_to_offset(BufferPoint::new(row, 0));
        let line_end = text.point_to_offset(BufferPoint::new(row, text.line_len(row)));
        let range = from.max(line_start)..to.min(line_end).max(from.max(line_start) + 1);
        let ids = hits
            .into_iter()
            .map(|(_, comment)| comment.id.clone())
            .collect();
        Some(self.hover_target(range, ids))
    }
}
