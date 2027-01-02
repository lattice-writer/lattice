use super::*;

thread_local! {
    pub static COMPARISONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn changes(base: &str, current: &str) -> Vec<(bool, String)> {
    hunks(base, current)
        .iter()
        .flat_map(|hunk| {
            let mut out = Vec::new();
            if hunk.base_to > hunk.base_from {
                out.push((true, hunk.removed(base).to_string()));
            }
            if hunk.to > hunk.from {
                out.push((false, hunk.added(current).to_string()));
            }
            out
        })
        .collect()
}

/// Every hunk's reject at once: what Reject all leaves.
fn reject_all_edits(base: &str, hunks: &[Hunk]) -> Vec<Edit> {
    hunks.iter().map(|hunk| reject_edit(base, hunk)).collect()
}

mod removal;
mod undo;

#[test]
fn nothing_when_the_text_is_the_base() {
    assert!(hunks("Same text.\n", "Same text.\n").is_empty());
}

mod trim;

#[test]
fn a_corrected_word_not_its_whole_line() {
    let base = "\\section{Intro}\nAttention lets a decoder look at encoder states.\nMore.\n";
    let current = "\\section{Intro}\nAttention lets a decoder retrieve encoder states.\nMore.\n";
    let found = hunks(base, current);
    assert_eq!(found.len(), 1);
    assert_eq!(
        changes(base, current),
        vec![(true, "look at".into()), (false, "retrieve".into())]
    );
    assert_eq!(found[0].from, current.find("retrieve").unwrap());
}

#[test]
fn distant_paragraphs_stay_apart() {
    let base = "One two three.\n\nFour five six.\n";
    let current = "One 2 three.\n\nFour five 6.\n";
    let inserted: Vec<_> = changes(base, current)
        .into_iter()
        .filter(|(deleted, _)| !deleted)
        .map(|(_, text)| text)
        .collect();
    assert_eq!(inserted, ["2", "6"]);
}

#[test]
fn chinese_reads_a_character_at_a_time() {
    let base = "我们提出了一种新方法。\n";
    let current = "我们提出了一种简单方法。\n";
    assert_eq!(
        changes(base, current),
        vec![(true, "新".into()), (false, "简单".into())]
    );
}

#[test]
fn a_command_name_changes_not_its_slash() {
    let base = "See \\emph{this}.\n";
    let current = "See \\textbf{this}.\n";
    assert_eq!(
        changes(base, current),
        vec![(true, "emph".into()), (false, "textbf".into())]
    );
}

#[test]
fn accept_and_reject_a_replacement() {
    let base = "We look at states.\nThen more.\n";
    let current = "We retrieve states.\nThen more.\n";
    let hunk = hunks(base, current)[0];
    let accepted = accepted_base(base, current, &hunk);
    assert_eq!(accepted, current);
    assert!(hunks(&accepted, current).is_empty());
    assert_eq!(apply(current, &[reject_edit(base, &hunk)]), base);
}

#[test]
fn one_accepted_of_several() {
    let base = "Alpha beta.\n\nGamma delta.\n";
    let current = "Alpha BETA.\n\nGamma DELTA.\n";
    let found = hunks(base, current);
    let accepted = accepted_base(base, current, &found[0]);
    assert_eq!(accepted, "Alpha BETA.\n\nGamma delta.\n");
    assert_eq!(
        changes(&accepted, current),
        vec![(true, "delta".into()), (false, "DELTA".into())]
    );
}

#[test]
fn reject_all_goes_back_to_the_base() {
    let base = "Alpha beta.\n\nGamma delta.\n\nEpsilon.\n";
    let current = "Alpha BETA.\n\nGamma.\n\nEpsilon zeta.\n\nNew paragraph.\n";
    assert_eq!(
        apply(current, &reject_all_edits(base, &hunks(base, current))),
        base
    );
}

#[test]
fn a_coauthors_edit_moves_the_base() {
    let base = "The model is fast.\nIt is small.\n";
    let before = "The model is quick.\nIt is small.\n";
    let at = before.find("small").unwrap();
    let remote = [Edit {
        range: at..at + 5,
        insert: "tiny".into(),
    }];
    let after = apply(before, &remote);
    let (advanced, touched) = advanced_base(base, &hunks(base, before), &remote);
    assert_eq!(advanced, "The model is fast.\nIt is tiny.\n");
    assert!(!touched);
    assert_eq!(
        changes(&advanced, &after),
        vec![(true, "fast".into()), (false, "quick".into())]
    );
    assert_eq!(base_after(base, before, &after), (advanced, false));
}

#[test]
fn coauthor_words_inside_the_writers_insertion_survive_its_reject() {
    let base = "Results.\n";
    let before = "Results are strong.\n";
    let at = before.find("strong").unwrap();
    let remote = [Edit {
        range: at..at,
        insert: "very ".into(),
    }];
    let after = apply(before, &remote);
    let (advanced, touched) = advanced_base(base, &hunks(base, before), &remote);
    assert!(touched);
    assert!(advanced.contains("very "));
    let rejected = apply(
        &after,
        &reject_all_edits(&advanced, &hunks(&advanced, &after)),
    );
    assert_eq!(rejected, advanced);
}

#[test]
fn a_coauthors_deletion_up_to_the_writers_replacement_keeps_its_base_text() {
    let base = "The old cat.\n";
    let before = "The new cat.\n";
    assert_eq!(hunks(base, before).len(), 1);
    let remote = [Edit {
        range: 0..4,
        insert: String::new(),
    }];
    let after = apply(before, &remote);
    let (advanced, _) = advanced_base(base, &hunks(base, before), &remote);
    assert_eq!(advanced, "old cat.\n");
    let rejected = apply(
        &after,
        &reject_all_edits(&advanced, &hunks(&advanced, &after)),
    );
    assert_eq!(rejected, "old cat.\n");
}

#[test]
fn a_coauthors_deletion_up_to_the_writers_deletion_keeps_its_base_text() {
    let base = "The old cat.\n";
    let before = "The cat.\n";
    let found = hunks(base, before);
    assert_eq!(found.len(), 1);
    let remote = [Edit {
        range: 0..found[0].from,
        insert: String::new(),
    }];
    let after = apply(before, &remote);
    let (advanced, _) = advanced_base(base, &found, &remote);
    assert_eq!(advanced, &base[found[0].from..]);
    let rejected = apply(
        &after,
        &reject_all_edits(&advanced, &hunks(&advanced, &after)),
    );
    assert_eq!(rejected, advanced);
}

/// Intent: with only the Agent's changes marked, typing never alters the
/// original a rejection writes back, in the source or in a page.
#[test]
fn typing_inside_a_waiting_change_leaves_the_original_alone() {
    for buffer in [false, true] {
        inside_a_waiting_change(buffer);
    }
}

fn inside_a_waiting_change(buffer: bool) {
    let base = "The cat sat.\n";
    let seen = "The dog sat.\n";
    let typed = |text| beside(buffer, base, seen, text);
    assert_eq!(typed("The dogs sat.\n"), ("The cat sat.\n".into(), true));
    assert_eq!(typed("The cat sat.\n"), ("The cat sat.\n".into(), true));
    assert_eq!(
        typed("The big dog sat.\n"),
        ("The big cat sat.\n".into(), false)
    );
    assert_eq!(
        typed("The dog sat down.\n"),
        ("The cat sat down.\n".into(), false)
    );
    assert_eq!(typed("A dog sat.\n"), ("A cat sat.\n".into(), false));
    // Beside what was taken out, which stays in the original.
    assert_eq!(
        beside(buffer, "One two three.\n", "One three.\n", "1 three.\n"),
        ("1 two three.\n".into(), false)
    );
}

/// Intent: in the source, a letter that lengthens the Agent's word stays with
/// the change, and a word typed after it joins the original. The buffer tells
/// such typing as an insertion at the change's end, not as a new word.
#[test]
fn a_letter_added_to_the_agents_word_stays_with_the_change() {
    let base = "The cat sat.\n";
    let typed = |text, insert: &str| {
        let made = vec![Edit {
            range: 7..7,
            insert: insert.to_string(),
        }];
        let (base, inside, _) = base_beside(base, "The dog sat.\n", text, Some(made), None);
        (base, inside)
    };
    assert_eq!(
        typed("The dogs sat.\n", "s"),
        ("The cat sat.\n".into(), true)
    );
    assert_eq!(
        typed("The dog quickly sat.\n", " quickly"),
        ("The cat quickly sat.\n".into(), false)
    );
}

/// Intent: a word typed a letter at a time against the front of the Agent's
/// word leaves no part of itself in the original.
#[test]
fn a_word_typed_against_the_agents_word_leaves_the_original_whole() {
    let base = "The cat sat.\n";
    let (mut based, mut seen, mut run) = (base.to_string(), "The dog sat.\n", None);
    for (at, key, text) in [
        (4, "b", "The bdog sat.\n"),
        (5, "i", "The bidog sat.\n"),
        (6, "g", "The bigdog sat.\n"),
        (7, " ", "The big dog sat.\n"),
    ] {
        let made = vec![Edit {
            range: at..at,
            insert: key.to_string(),
        }];
        (based, _, run) = base_beside(&based, seen, text, Some(made), run);
        seen = text;
    }
    assert_eq!(based, "The big cat sat.\n");
}

/// Intent: a sentence typed a character at a time straight before the Agent's
/// is the writer's, and rejecting keeps it.
#[test]
fn a_sentence_typed_before_the_agents_is_kept() {
    let seen = "A dog ran off.\n";
    let mut typing = Typing::new("The cat sat.\n", seen, true);
    typing.typed(keys(seen, "", "", "We waited here. "));
    assert_eq!(typing.base, "We waited here. The cat sat.\n");

    // A comma shared with the original splits the comparison on the way.
    let mut typing = Typing::new("First, the cat sat.\n", seen, true);
    typing.typed(keys(seen, "", "", "Then, we left. "));
    assert_eq!(typing.base, "Then, we left. First, the cat sat.\n");
}

/// Intent: in a Visual editor, a sentence typed before the Agent's that starts
/// with the same characters stays out of the change and whole in the original.
#[test]
fn a_sentence_typed_before_the_agents_in_a_visual_editor_is_whole() {
    for (base, seen, words, whole) in [
        (
            "First, the cat sat.\n",
            "The dog ran.\n",
            "Then, we left. ",
            "Then, we left. First, the cat sat.\n",
        ),
        (
            "首先，结果很好。\n",
            "我们用新方法。\n",
            "然后，我们测试。",
            "然后，我们测试。首先，结果很好。\n",
        ),
    ] {
        let mut typing = Typing::new(base, seen, false);
        typing.typed(keys(seen, "", "", words));
        assert_eq!(typing.base, whole);
    }
}

/// Intent: wrapping the Agent's words in brackets, one step of two edits, and
/// typing on never moves those words into the original.
#[test]
fn brackets_around_the_agents_words_keep_them_out_of_the_original() {
    let insert = |at, text: &str| Edit {
        range: at..at,
        insert: text.to_string(),
    };
    let wrapped = "(A dog) ran off.\n";
    let (base, _, run) = base_beside(
        "The cat sat.\n",
        "A dog ran off.\n",
        wrapped,
        Some(vec![insert(0, "("), insert(5, ")")]),
        None,
    );
    let (base, _, _) = base_beside(
        &base,
        wrapped,
        "(A dog), ran off.\n",
        Some(vec![insert(7, ",")]),
        run,
    );
    assert_eq!(base, "(The cat sat.\n");
}

/// Intent: deleting or typing right beside the Agent's change in the source
/// never puts a word nobody wrote into the original.
#[test]
fn editing_beside_a_change_leaves_the_original_whole() {
    // The word in front backspaced, beside a changed and a removed word.
    for (base, seen, before, length) in [
        ("A big cat sat.\n", "A big dog sat.\n", "A big ", 4),
        ("One two three four.\n", "One two four.\n", "One two ", 4),
    ] {
        let mut typing = Typing::new(base, seen, true);
        typing.typed(backspaces(seen, before, length));
        assert_eq!(typing.base, base);
    }
    // The space on either side of the changed word deleted and typed again.
    let (base, seen) = ("The cat sat.\n", "The dog sat.\n");
    for before in ["The dog ", "The "] {
        let mut typing = Typing::new(base, seen, true);
        typing.typed(backspaces(seen, before, 1));
        let at = before.len() - 1;
        let joined = typing.seen.clone();
        typing.typed(keys(&joined, &joined[..at], "", " "));
        assert_eq!(typing.base, base, "{before}");
    }
    // Typed against the word after a removal.
    let seen = "It is likely.\n";
    let mut typing = Typing::new("It is very likely.\n", seen, true);
    typing.typed(keys(seen, "It is ", "", "un"));
    assert_eq!(typing.base, "It is very unlikely.\n");
}

/// A text and the edit the source's buffer made to reach it.
type Step = (String, Edit);

/// The step from `seen` to a `text` one stretch away.
fn step_to(seen: &str, text: String) -> Step {
    let head = shared(seen.chars(), text.chars());
    let tail = shared(seen[head..].chars().rev(), text[head..].chars().rev());
    let edit = Edit {
        range: head..seen.len() - tail,
        insert: text[head..text.len() - tail].to_string(),
    };
    (text, edit)
}

/// `states` one after another from `seen`.
fn steps<const N: usize>(seen: &str, states: [&str; N]) -> Vec<Step> {
    let mut at = seen.to_string();
    states
        .map(|text| {
            let step = step_to(&at, text.to_string());
            at = text.to_string();
            step
        })
        .into()
}

/// Backspace pressed `length` times after `before` in `seen`.
fn backspaces(seen: &str, before: &str, length: usize) -> Vec<Step> {
    let mut at = seen.to_string();
    (0..length)
        .map(|gone| {
            let end = before.len() - gone;
            at.remove(end - 1);
            let edit = Edit {
                range: end - 1..end,
                insert: String::new(),
            };
            (at.clone(), edit)
        })
        .collect()
}

/// One edit with no run of typing before it, told by the source's buffer or
/// read from the two texts.
fn beside(buffer: bool, base: &str, seen: &str, text: &str) -> (String, bool) {
    let made = buffer.then(|| vec![step_to(seen, text.to_string()).1]);
    let (base, inside, _) = base_beside(base, seen, text, made, None);
    (base, inside)
}

/// What the observer keeps between keystrokes.
struct Typing {
    base: String,
    seen: String,
    run: Option<TypingRun>,
    /// Told by the source's buffer, not read from the two texts.
    buffer: bool,
}

impl Typing {
    fn new(base: &str, seen: &str, buffer: bool) -> Self {
        Typing {
            base: base.to_string(),
            seen: seen.to_string(),
            run: None,
            buffer,
        }
    }

    /// The original after every step of `keys`.
    fn typed(&mut self, keys: impl IntoIterator<Item = Step>) -> &str {
        for (text, edit) in keys {
            let made = self.buffer.then(|| vec![edit]);
            let (base, _, run) = base_beside(&self.base, &self.seen, &text, made, self.run.take());
            (self.base, self.seen, self.run) = (base, text, run);
        }
        &self.base
    }
}

fn typed(buffer: bool, base: &str, seen: &str, keys: impl IntoIterator<Item = Step>) -> String {
    Typing::new(base, seen, buffer).typed(keys).to_string()
}

/// `words` typed a character at a time after `before` in `seen`, the first
/// one replacing `over`.
fn keys(seen: &str, before: &str, over: &str, words: &str) -> Vec<Step> {
    let start = seen.find(before).expect("the place") + before.len();
    let rest = &seen[start + over.len()..];
    words
        .char_indices()
        .map(|(at, c)| {
            let typed = &words[..at + c.len_utf8()];
            let gone = if at == 0 { over.len() } else { 0 };
            let edit = Edit {
                range: start + at..start + at + gone,
                insert: c.to_string(),
            };
            (format!("{}{typed}{rest}", &seen[..start]), edit)
        })
        .collect()
}

/// Intent: the original survives whatever is typed around and into a
/// waiting change, one edit after another.
#[test]
fn the_original_holds_through_a_run_of_typing() {
    for buffer in [false, true] {
        through_a_run_of_typing(buffer);
    }
}

fn through_a_run_of_typing(buffer: bool) {
    let states = [
        "The dogs sat.\n",
        "The dogs sat. Then.\n",
        "The hotdogs sat. Then.\n",
        "Now the hotdogs sat. Then.\n",
        "Now the hotdogs sat.\n",
    ];
    assert_eq!(
        typed(
            buffer,
            "The cat sat.\n",
            "The dog sat.\n",
            steps("The dog sat.\n", states)
        ),
        "Now the cat sat.\n"
    );

    // Words over a changed word, then a sentence over a rewritten one.
    for (base, seen, over, words) in [
        ("The cat sat.\n", "The dog sat.\n", "dog", "big bird"),
        ("The cat sat.\n", "The dog sat.\n", "dog", "drone"),
        (
            "One. It was slow today. End.\n",
            "One. This took ages. End.\n",
            "This took ages.",
            "We waited two days.",
        ),
    ] {
        let before = &seen[..seen.find(over).expect("what goes")];
        let got = typed(buffer, base, seen, keys(seen, before, over, words));
        assert_eq!(got, base, "{words}");
    }

    // A sentence typed over the Agent's: starting as the original does, as the
    // Agent's does, or only at its end, in words and in Chinese.
    for (base, seen, over, words) in [
        (
            "Intro. The cat sat. End.\n",
            "Intro. A dog ran. End.\n",
            "A dog ran.",
            "The bird flew away.",
        ),
        (
            "Intro. The cat sat. End.\n",
            "Intro. A dog ran. End.\n",
            "A dog ran.",
            "A bird flew away.",
        ),
        (
            "Intro. The cat sat. End.\n",
            "Intro. A dog ran. End.\n",
            "ran",
            "slept badly",
        ),
        (
            "今天很慢。结束。\n",
            "我们等了很久。结束。\n",
            "我们等了很久。",
            "我们走了两天。",
        ),
        (
            "今天很慢。结束。\n",
            "这花了很久。结束。\n",
            "这花了很久。",
            "今年我们等了两天。",
        ),
    ] {
        let before = &seen[..seen.find(over).expect("what goes")];
        let got = typed(buffer, base, seen, keys(seen, before, over, words));
        assert_eq!(got, base, "{words}");
    }

    // Punctuation typed equals the mark after the change: a diff can place it
    // past that mark, and the first character typed too.
    for (base, seen, over, words) in [
        (
            "The cat sat, then left.\n",
            "A dog ran, then left.\n",
            "A dog ran",
            "The bird sang, danced",
        ),
        (
            "我们用旧方法训练模型，结果很好。\n",
            "本文采用新方法训练网络，结果很好。\n",
            "本文采用新方法训练网络",
            "我们提出一种结构，并训练它",
        ),
        ("他慢慢走。\n", "他跑步走。\n", "跑步", "走着"),
        (
            "旧句。我们走。\n",
            "新话。我们走。\n",
            "新话。",
            "我想了想。",
        ),
    ] {
        let start = seen.find(over).expect("what goes");
        let got = typed(buffer, base, seen, keys(seen, &seen[..start], over, words));
        assert_eq!(got, base, "{words}");
    }

    // A clause put in past the comma reads as if it ended the run.
    let seen = "A dog ran, then left.\n";
    let mut typing = Typing::new("The cat sat, then left.\n", seen, buffer);
    typing.typed(keys(seen, "", "A dog ran", "The bird flew"));
    assert_eq!(
        typing.typed([step_to(
            &typing.seen,
            "The bird flew, slowly, then left.\n".to_string()
        )]),
        "The cat sat, slowly, then left.\n"
    );

    // An edit elsewhere in the middle of the sentence, the Agent's, only moves
    // the run of typing.
    let original = "Title.\n\nIt was slow today. End.\n";
    let mut typing = Typing::new(original, "Title.\n\nThis took ages. End.\n", buffer);
    typing.typed(keys(
        &typing.seen.clone(),
        "\n\n",
        "This took ages.",
        "We waited",
    ));
    let agent = typing.seen.replace("Title.", "A new title.");
    typing.run = typing
        .run
        .take()
        .and_then(|run| run.follow(&typing.seen, &agent));
    typing.seen = agent;
    typing.typed(keys(&typing.seen.clone(), "We waited", "", " two days."));
    assert_eq!(typing.base, original);

    // Accepted before the typing goes on: the rest joins the original.
    let mut typing = Typing::new("The cat sat.\n", "The dog sat.\n", buffer);
    typing.typed(keys("The dog sat.\n", "The ", "dog", "big"));
    typing.base = typing.seen.clone();
    let texts = keys(&typing.seen.clone(), "big", "", " bird");
    assert_eq!(typing.typed(texts), "The big bird sat.\n");

    // Typed after a word the writer only made longer.
    let states = ["The dogs sat.\n", "The dogs quickly sat.\n"];
    assert_eq!(
        typed(
            buffer,
            "The cat sat.\n",
            "The dog sat.\n",
            steps("The dog sat.\n", states)
        ),
        "The cat quickly sat.\n"
    );

    // A new sentence where one was only removed joins the original beside it.
    let seen = "We ran it. We stopped.\n";
    let texts = keys(seen, "We ran it. ", "", "It took days. ");
    assert_eq!(
        typed(buffer, "We ran it. It was slow. We stopped.\n", seen, texts),
        "We ran it. It was slow. It took days. We stopped.\n"
    );

    // Typed at the end of the paragraph above a removed one.
    let seen = "A.\n\nC.\n";
    assert_eq!(
        typed(
            buffer,
            "A.\n\nB.\n\nC.\n",
            seen,
            keys(seen, "A.", "", " More words.")
        ),
        "A. More words.\n\nB.\n\nC.\n"
    );

    // What was only removed, put back: the removal is over.
    for (base, seen, text) in [
        (
            "A cat.\n\nX.\n\nB.\n\nC.\n",
            "A dog.\n\nX.\n\nC.\n",
            "A dog.\n\nX.\n\nB.\n\nC.\n",
        ),
        (
            "A cat. One two three.\n",
            "A dog. One three.\n",
            "A dog. One two three.\n",
        ),
        (
            "A cat.\n$$\nx\n$$\n$$\ny\n$$\nEnd.\n",
            "A dog.\n$$\nx\n$$\nEnd.\n",
            "A dog.\n$$\nx\n$$\n$$\ny\n$$\nEnd.\n",
        ),
    ] {
        assert_eq!(beside(buffer, base, seen, text).0, base);
    }
    let seen = "One three.\n";
    assert_eq!(
        typed(
            buffer,
            "One two three.\n",
            seen,
            keys(seen, "One ", "", "two ")
        ),
        "One two three.\n"
    );
}

/// Intent: what is pasted over a change stays with it, the punctuation it
/// shares with its neighbours included.
#[test]
fn a_paste_over_a_change_stays_with_it_by_the_buffers_edit() {
    let base = "大约需要两天。表一列出所有数值，并给出以后的工作。\n";
    let seen = "大约需要两天。图二给出训练曲线。并给出以后的工作。\n";
    let text = "大约需要两天。也更稳定。我们先收集数据，并给出以后的工作。\n";
    let pasted = Edit {
        range: "大约需要两天。".len()..seen.find("并给出").expect("what follows"),
        insert: "也更稳定。我们先收集数据，".into(),
    };
    let (got, inside, _) = base_beside(base, seen, text, Some(vec![pasted]), None);
    assert_eq!((got.as_str(), inside), (base, true));

    // Edits left from another text are not the ones that made this one.
    let stale = Edit {
        range: 0..3,
        insert: "x".into(),
    };
    assert_eq!(
        base_beside(
            "A cat.\n",
            "A dog.\n",
            "A dog. End.\n",
            Some(vec![stale]),
            None
        )
        .0,
        "A cat. End.\n"
    );
}

/// Intent: only the Agent's changes wait, so what one wide edit of the writer's
/// only carries along joins the original.
#[test]
fn a_wide_edit_over_a_change_keeps_the_writers_part() {
    // Format document: one edit from the first indent to the last.
    let base = "\\begin{itemize}\n\\item The cat sat.\n\\item It left.\n\\item Night fell.\n\\end{itemize}\n";
    let seen = "\\begin{itemize}\n\\item The dog sat.\n\\item It left.\n\\item Night fell.\n\\end{itemize}\n";
    let formatted = "\\begin{itemize}\n  \\item The dog sat.\n  \\item It left.\n  \\item Night fell.\n\\end{itemize}\n";
    let from = seen.find("\\item").expect("the first item");
    let to = seen.find("\\item Night").expect("the last item");
    let format = Edit {
        range: from..to,
        insert: "  \\item The dog sat.\n  \\item It left.\n  ".into(),
    };
    let (based, _, run) = base_beside(base, seen, formatted, Some(vec![format]), None);
    assert_eq!(
        based,
        "\\begin{itemize}\n  \\item The cat sat.\n  \\item It left.\n  \\item Night fell.\n\\end{itemize}\n"
    );
    // Typing on another line afterwards is the writer's too.
    let mut typing = Typing::new(&based, formatted, false);
    typing.run = run;
    let texts = keys(formatted, "It left.", "", " It came back.");
    assert_eq!(
        typing.typed(texts),
        "\\begin{itemize}\n  \\item The cat sat.\n  \\item It left. It came back.\n  \\item Night fell.\n\\end{itemize}\n"
    );

    // A line pasted again with another of its words changed.
    let seen = "The dog sat. It was cold. Snow fell.\n";
    let text = "The dog sat. It was cold. Rain fell.\n";
    let pasted = Edit {
        range: 0..seen.len() - 1,
        insert: "The dog sat. It was cold. Rain fell.".into(),
    };
    assert_eq!(
        base_beside(
            "The cat sat. It was cold. Snow fell.\n",
            seen,
            text,
            Some(vec![pasted]),
            None
        )
        .0,
        "The cat sat. It was cold. Rain fell.\n"
    );
}

/// Intent: lines the writer pastes other text over and takes back with undo are
/// not moved in the original.
#[test]
fn lines_replaced_and_undone_leave_the_original_alone() {
    for (base, theirs, agents, pasted) in [
        (
            "The cat sat.\nIt left, and we waited.\nSnow fell.\n",
            "cat",
            "dog",
            "A bird sang.\nThen it flew, and we ate.",
        ),
        (
            "我们用旧方法训练模型。\n结果很好。\n后面还有。\n",
            "旧",
            "新",
            "本文的结果更好。",
        ),
    ] {
        let seen = base.replace(theirs, agents);
        let over = seen.match_indices('\n').nth(1).expect("two lines").0;
        let text = format!("{pasted}{}", &seen[over..]);
        let paste = Edit {
            range: 0..over,
            insert: pasted.into(),
        };
        let (based, _, run) = base_beside(base, &seen, &text, Some(vec![paste]), None);
        assert_eq!(based, base);
        let undo = Edit {
            range: 0..pasted.len(),
            insert: seen[..over].into(),
        };
        let (based, _, _) = base_beside(&based, &text, &seen, Some(vec![undo]), run);
        assert_eq!(based, base);
    }
}

/// Intent: after another version of a file comes in, typing goes on as usual.
#[test]
fn a_run_of_typing_from_another_text_is_dropped() {
    // Left from a longer text.
    let filler = "More words here. ".repeat(6);
    let base = format!("Intro.\n\n{filler}The cat sat. End.\n");
    let seen = format!("Intro.\n\n{filler}A dog ran. End.\n");
    let mut typing = Typing::new(&base, &seen, false);
    typing.typed(keys(&seen, &filler, "A dog ran.", "The bird flew."));
    typing.base = "Intro. The cat sat.\n".into();
    typing.seen = "Intro. A dog sat.\n".into();
    assert_eq!(
        typing.typed([step_to(&typing.seen, "Intro. A dog sat.x\n".to_string())]),
        "Intro. The cat sat.x\n"
    );

    // One whose offsets now fall inside a character.
    let mut typing = Typing::new(
        "引言。今天很慢。结束。\n",
        "引言。这花了很久。结束。\n",
        false,
    );
    let texts = keys(&typing.seen, "引言。", "这花了很久。", "我们等了两天。");
    typing.typed(texts);
    typing.base = "A 引言。今天很慢。后面还有一段话，说明结果。\n".into();
    typing.seen = "A 引言。今天很慢。后面还有一段话，给出结果。\n".into();
    let text = "A 引言。今天很慢。后面还有一段话，给出结果。x\n".to_string();
    assert_eq!(
        typing.typed([step_to(&typing.seen, text)]),
        "A 引言。今天很慢。后面还有一段话，说明结果。x\n"
    );
}

/// Intent: one edit moves an original once, however often it is heard of.
#[test]
fn an_edit_the_base_already_has_is_not_made_again() {
    // Accepted as it was read, then named by the sync or merge.
    assert_eq!(
        base_after("The dog sat.\n", "The cat sat.\n", "The dog sat.\n").0,
        "The dog sat.\n"
    );
    // Typed while a merge was open, then committed with it.
    assert_eq!(
        base_after(
            "A typed.\n\nB.\n\nC cat.\n",
            "A.\n\nB.\n\nC dog.\n",
            "A typed.\n\nB, theirs.\n\nC dog.\n"
        )
        .0,
        "A typed.\n\nB, theirs.\n\nC cat.\n"
    );

    // Typed one space from a change that waits.
    assert_eq!(
        base_after("The dog ran.\n", "The cat flew.\n", "The dog flew.\n").0,
        "The dog ran.\n"
    );
    // A block whose first and last lines repeat: in the base already, and new.
    let one = "A cat.\n$$\nx\n$$\nEnd.\n";
    let both = "A cat.\n$$\nx\n$$\n$$\ny\n$$\nEnd.\n";
    let dog = |text: &str| text.replace("cat", "dog");
    assert_eq!(base_after(both, &dog(one), &dog(both)).0, both);
    assert_eq!(base_after(one, &dog(one), &dog(both)).0, both);

    // A repeated line put in, or taken out, that the two diffs place apart
    // by more than its own length.
    for (base, before, after) in [
        (
            "A cat.\nx\nx\nEnd.\n",
            "A dog.\nx\nEnd.\n",
            "A dog.\nx\nx\nEnd.\n",
        ),
        (
            "A cat.\nx\nx\nx\nEnd.\n",
            "A dog.\nx\nx\nx\nx\nEnd.\n",
            "A dog.\nx\nx\nx\nEnd.\n",
        ),
    ] {
        assert_eq!(base_after(base, before, after).0, base);
    }
}

/// Intent: a co-author's edit of text the writer changed is told of, also
/// when the original takes nothing from it.
#[test]
fn a_coauthor_deleting_the_writers_word_is_noticed() {
    assert_eq!(
        base_after(
            "Results.\n",
            "Results are very strong.\n",
            "Results are strong.\n"
        ),
        ("Results.\n".to_string(), true)
    );
}

/// Intent: a sync never reads the whole file once for each of its edits.
#[test]
fn a_sync_compares_only_beside_what_waits() {
    let lines = |word: &str| -> String { (0..40).map(|n| format!("Line {n} {word}.\n")).collect() };
    COMPARISONS.set(0);
    let (base, _) = base_after(
        &format!("A cat.\n{}", lines("old")),
        &format!("A dog.\n{}", lines("old")),
        &format!("A dog.\n{}", lines("new")),
    );
    assert_eq!(base, format!("A cat.\n{}", lines("new")));
    assert!(COMPARISONS.get() <= 3, "{}", COMPARISONS.get());
}

#[test]
fn stepping_wraps_round() {
    let found = hunks("a b c d\n", "a B c D\n");
    assert_eq!(found.len(), 2);
    assert_eq!(step(&found, 0, 0, true), Some(0));
    assert_eq!(step(&found, found[1].from, found[1].to, true), Some(0));
    assert_eq!(step(&found, 0, 0, false), Some(1));
    assert_eq!(hunk_at(&found, found[1].to, false), Some(1));
    assert_eq!(hunk_at(&found, 1, true), Some(0));
}
