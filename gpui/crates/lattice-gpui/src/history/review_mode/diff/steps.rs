//! The states the writer's edits to a file went through, so an edit that
//! brings one back, as an undo does, brings its original back with it. The
//! two texts alone read an undo as new typing, which can leave the writer's
//! words out of the original or take the Agent's into it.

use std::collections::VecDeque;

use lattice_core::project::Touch;

use super::{Edit, TypingRun, base_beside};

/// Bytes of texts and originals kept for one file, oldest dropped first. An
/// edit that goes further back than that is read as typing.
const KEPT_BYTES: usize = 16 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct State {
    pub text: String,
    pub base: String,
    pub run: Option<TypingRun>,
    /// Who wrote where in `text`.
    pub touches: Vec<Touch>,
}

/// One edit of the writer's.
pub struct Stepped {
    pub base: String,
    /// Something of it stayed inside a waiting change.
    pub inside: bool,
    pub run: Option<TypingRun>,
    /// Who wrote where, when the edit brought an earlier state back.
    pub touches: Option<Vec<Touch>>,
}

/// One file's states, oldest first.
#[derive(Debug, Default)]
pub struct Steps(VecDeque<State>);

impl Steps {
    /// The writer's edit took `from` to `text`; `made` as for
    /// [`base_beside`].
    pub fn edit(&mut self, from: State, text: &str, made: Option<Vec<Edit>>) -> Stepped {
        // Anything else that moved the text or the original since, such as an
        // Accept, a Reject or another writer, ends what came before: none of
        // those originals may come back.
        match self.0.back() {
            Some(newest) if newest.text == from.text && newest.base == from.base => {
                self.0.pop_back();
            }
            _ => self.0.clear(),
        }
        self.0.push_back(from.clone());
        let back = self.0.iter().rposition(|state| state.text == text);
        let (to, stepped) = match back.and_then(|at| self.0.remove(at)) {
            Some(state) => {
                let stepped = Stepped {
                    base: state.base.clone(),
                    inside: false,
                    run: state.run.clone(),
                    touches: Some(state.touches.clone()),
                };
                (state, stepped)
            }
            None => {
                let (base, inside, run) = base_beside(&from.base, &from.text, text, made, from.run);
                let state = State {
                    text: text.to_string(),
                    base: base.clone(),
                    run: run.clone(),
                    // Known once the writer's next edit leaves this state.
                    touches: Vec::new(),
                };
                let stepped = Stepped {
                    base,
                    inside,
                    run,
                    touches: None,
                };
                (state, stepped)
            }
        };
        self.0.push_back(to);
        let mut bytes = 0;
        let kept = self
            .0
            .iter()
            .rev()
            .take_while(|state| {
                bytes += state.text.len() + state.base.len();
                bytes <= KEPT_BYTES
            })
            .count();
        // The newest says whether the rest still hold.
        self.0.drain(..self.0.len() - kept.max(1));
        stepped
    }
}
