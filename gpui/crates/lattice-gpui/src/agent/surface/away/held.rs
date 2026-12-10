//! The page's confirmations on their way to the window's dialog
//! (`away.rs`): held while the project is in the background or the dialog
//! is busy, and handed out one at a time, in the order the page asked them,
//! once the project is in front and the dialog is free.
//!
//! The dialog holds one question, and a question asked over another
//! replaces it (`confirm::ask`), so the page's confirmations never go to it
//! at once: one asked over another would be cancelled for the writer.

use std::collections::VecDeque;

/// The confirmations, by request id, in the order the page asked them.
pub(in crate::agent::surface) struct Held<T> {
    queue: VecDeque<(u64, T)>,
    /// One of them is in the dialog, or its answer is on its way: the
    /// dialog lets go of a question before its answer arrives.
    asking: bool,
}

impl<T> Default for Held<T> {
    fn default() -> Self {
        Self {
            queue: VecDeque::new(),
            asking: false,
        }
    }
}

impl<T> Held<T> {
    /// One of them waits on the writer: in the dialog, or for it.
    pub(in crate::agent::surface) fn waits(&self) -> bool {
        self.asking || !self.queue.is_empty()
    }

    /// The next one waits only for the dialog to be free.
    pub(in crate::agent::surface) fn waits_for_dialog(&self) -> bool {
        !self.asking && !self.queue.is_empty()
    }

    pub(in crate::agent::surface) fn hold(&mut self, id: u64, question: T) {
        self.queue.push_back((id, question));
    }

    /// The one to ask now: the first, once the project is in front
    /// (`front`), none of them is in the dialog and the dialog is free.
    pub(in crate::agent::surface) fn next(
        &mut self,
        front: bool,
        dialog_free: bool,
    ) -> Option<(u64, T)> {
        if !front || !dialog_free || self.asking {
            return None;
        }
        let next = self.queue.pop_front()?;
        self.asking = true;
        Some(next)
    }

    /// The writer answered the one asked.
    pub(in crate::agent::surface) fn answered(&mut self) {
        self.asking = false;
    }

    /// Another question took the dialog before the writer answered: the one
    /// asked is first again.
    pub(in crate::agent::surface) fn replaced(&mut self, id: u64, question: T) {
        self.asking = false;
        self.queue.push_front((id, question));
    }

    /// The tab is going: the ids of those never asked.
    pub(in crate::agent::surface) fn drain(&mut self) -> Vec<u64> {
        self.queue.drain(..).map(|(id, _)| id).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::Held;

    /// What happens around the page, one step at a time.
    #[derive(Clone, Copy, Debug)]
    enum Step {
        /// The page asks a confirmation.
        Ask,
        /// The project goes behind another tab.
        Away,
        /// The project comes to the front.
        Front,
        /// Another part of the app asks its own question, over whatever the
        /// dialog shows.
        Other,
        /// The writer answers what the dialog shows.
        Answer,
        /// The answer of the page's question reaches the page: the dialog
        /// lets go of a question first and hands its answer on later.
        Deliver,
    }
    const STEPS: [Step; 6] = [
        Step::Ask,
        Step::Away,
        Step::Front,
        Step::Other,
        Step::Answer,
        Step::Deliver,
    ];

    #[derive(Clone, Copy, PartialEq, Debug)]
    enum Shown {
        Page(u64),
        Other,
    }

    /// The window around a page's `Held`, as `away.rs` drives it: after
    /// every step it hands the dialog the next confirmation it may ask.
    struct Window {
        held: Held<()>,
        front: bool,
        dialog: Option<Shown>,
        /// The answered confirmation whose answer is on its way.
        delivering: Option<u64>,
        asked: u64,
        answered: Vec<u64>,
    }

    impl Window {
        fn new() -> Self {
            Self {
                held: Held::default(),
                front: true,
                dialog: None,
                delivering: None,
                asked: 0,
                answered: Vec::new(),
            }
        }

        fn step(&mut self, step: Step, trace: &[Step]) {
            match step {
                Step::Ask => {
                    self.held.hold(self.asked, ());
                    self.asked += 1;
                }
                Step::Away => self.front = false,
                Step::Front => self.front = true,
                Step::Other => {
                    if let Some(Shown::Page(id)) = self.dialog {
                        self.held.replaced(id, ());
                    }
                    self.dialog = Some(Shown::Other);
                }
                Step::Answer => match self.dialog.take() {
                    Some(Shown::Page(id)) => self.delivering = Some(id),
                    Some(Shown::Other) | None => {}
                },
                Step::Deliver => {
                    if let Some(id) = self.delivering.take() {
                        self.held.answered();
                        // The rule: answered in the order the page asked.
                        assert_eq!(
                            Some(id),
                            (0..self.asked).find(|id| !self.answered.contains(id)),
                            "answered out of order after {trace:?}"
                        );
                        self.answered.push(id);
                    }
                }
            }
            if let Some((id, ())) = self.held.next(self.front, self.dialog.is_none()) {
                assert!(self.front, "asked while away after {trace:?}");
                assert!(
                    self.dialog.is_none() && self.delivering.is_none(),
                    "asked over another of the page's after {trace:?}"
                );
                self.dialog = Some(Shown::Page(id));
            }
        }
    }

    // A background project's confirmations wait, announced, and are asked
    // once it is in front, one at a time and in the order asked (each
    // project keeps its Agent behind its tab, lattice#1090): checked for
    // every order of up to 7 steps, then the project brought forward and
    // every question answered.
    #[test]
    fn every_confirmation_is_answered_once_in_the_order_asked() {
        const LONGEST: u32 = 7;
        for length in 0..=LONGEST {
            for mut code in 0..STEPS.len().pow(length) {
                let mut trace = Vec::new();
                for _ in 0..length {
                    trace.push(STEPS[code % STEPS.len()]);
                    code /= STEPS.len();
                }
                let mut window = Window::new();
                for (ix, step) in trace.iter().enumerate() {
                    window.step(*step, &trace[..=ix]);
                }
                // The project comes forward, the other question goes, and
                // the writer answers each question as it comes.
                window.step(Step::Front, &trace);
                if window.dialog == Some(Shown::Other) {
                    window.dialog = None;
                }
                for _ in 0..=2 * window.asked {
                    window.step(Step::Answer, &trace);
                    window.step(Step::Deliver, &trace);
                }
                assert_eq!(
                    window.answered,
                    (0..window.asked).collect::<Vec<_>>(),
                    "not every confirmation answered after {trace:?}"
                );
                assert!(!window.held.waits(), "still held after {trace:?}");
            }
        }
    }
}
