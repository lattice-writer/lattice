//! Intent: with the setting that marks the Agent's changes on, undoing the
//! writer's own edit gives back the original it had before.

use lattice_core::project::{Author, Touch};

use super::*;

/// The writer's edits to one file as the observer makes them.
struct Writer {
    steps: Steps,
    now: State,
    buffer: bool,
}

impl Writer {
    fn new(base: &str, seen: &str, touches: Vec<Touch>, buffer: bool) -> Self {
        Writer {
            steps: Steps::default(),
            now: State {
                text: seen.to_string(),
                base: base.to_string(),
                run: None,
                touches,
            },
            buffer,
        }
    }

    fn edits(&mut self, text: &str) -> &str {
        let made = self
            .buffer
            .then(|| vec![step_to(&self.now.text, text.to_string()).1]);
        let stepped = self.steps.edit(self.now.clone(), text, made);
        self.now = State {
            text: text.to_string(),
            base: stepped.base,
            run: stepped.run,
            touches: stepped.touches.unwrap_or_default(),
        };
        &self.now.base
    }
}

#[test]
fn a_paragraph_typed_over_and_undone_leaves_the_original_whole() {
    let base = "结果很稳定。我们讨论它的局限。\n";
    let seen = "结果很稳定。我们讨论它的不足。\n";
    let mut writer = Writer::new(base, seen, Vec::new(), false);
    let words = "我们先收集数据。";
    for (at, key) in words.char_indices() {
        writer.edits(&format!("{}\n", &words[..at + key.len_utf8()]));
    }
    assert_eq!(writer.edits(seen), base);
}

/// Taking the Agent's word out leaves nothing waiting; the undo must bring
/// the change back, under the Agent's name, not take the word into the
/// original.
#[test]
fn the_agents_word_deleted_and_undone_waits_again() {
    let agent = Touch {
        from: 4,
        to: 8,
        by: vec![Author::Agent],
    };
    for buffer in [true, false] {
        let (base, seen) = ("The cat sat.\n", "The big cat sat.\n");
        let mut writer = Writer::new(base, seen, vec![agent.clone()], buffer);
        writer.edits(base);
        assert_eq!(writer.edits(seen), base);
        assert_eq!(writer.now.touches, [agent.clone()]);
    }
}

#[test]
fn a_change_accepted_before_the_undo_stays_accepted() {
    let (base, seen) = ("The cat sat.\n", "The big cat sat.\n");
    let mut writer = Writer::new(base, seen, Vec::new(), true);
    writer.edits("The big cat sat. Then.\n");
    // Accept: the original becomes the text.
    writer.now.base = writer.now.text.clone();
    assert_eq!(writer.edits(seen), seen);
}
