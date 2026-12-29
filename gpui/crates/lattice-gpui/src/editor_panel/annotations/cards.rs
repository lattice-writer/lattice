//! The comment card a note's passage shows: the source editor's hover
//! provider for the panel's placed notes.

use std::{ops::Range, rc::Rc};

use gpui::App;
use language::Point as BufferPoint;
use lattice_core::project::EditorComment;
use lattice_editor::hover::{HoverProvider, HoverTarget};

use super::{EditorPanel, EditorPanelEvent, Placed};
use crate::annotations::{
    AnnotationRequest,
    card::{self, CardEvent},
};

/// The comment card over a note's passage, for every note on the text under
/// the pointer; anchored on the pointer's line, so the card hangs right over
/// it however many lines the passage takes.
pub(super) struct NoteCards {
    pub(super) placed: Placed,
    pub(super) panel: gpui::WeakEntity<EditorPanel>,
    pub(super) painted: Rc<std::cell::RefCell<Vec<card::PaintedNote>>>,
}

impl HoverProvider for NoteCards {
    fn target(
        &self,
        text: &language::BufferSnapshot,
        offset: usize,
        _: &App,
    ) -> Option<HoverTarget> {
        let placed = self.placed.borrow();
        let hits: Vec<(Range<usize>, EditorComment)> = placed
            .iter()
            .filter(|(range, _)| offset >= range.start && offset < range.end)
            .cloned()
            .collect();
        if hits.is_empty() {
            return None;
        }
        let from = hits.iter().map(|(range, _)| range.start).min()?.min(offset);
        let to = hits.iter().map(|(range, _)| range.end).max()?.max(offset);
        let row = text.offset_to_point(offset).row;
        let line_start = text.point_to_offset(BufferPoint::new(row, 0));
        let line_end = text.point_to_offset(BufferPoint::new(row, text.line_len(row)));
        let range = from.max(line_start)..to.min(line_end).max(from.max(line_start) + 1);
        let comments: Vec<EditorComment> = hits.into_iter().map(|(_, comment)| comment).collect();
        let panel = self.panel.clone();
        let painted = self.painted.clone();
        Some(HoverTarget {
            range,
            id: "annotation",
            card: Rc::new(move |context, _, cx| {
                // A note on a file of a linked project can go to Overleaf.
                let parts = card::CardParts {
                    share: panel
                        .upgrade()
                        .is_some_and(|panel| panel.read(cx).overleaf_save().is_some()),
                    painted: painted.clone(),
                };
                let panel = panel.clone();
                let on: card::CardAction = Rc::new(move |event, _, cx| {
                    let request = match event {
                        CardEvent::Resolve(id) => AnnotationRequest::Resolve(id),
                        CardEvent::Reply(id) => AnnotationRequest::Reply(id),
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
        })
    }
}
