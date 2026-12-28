//! Words the Agent only took out stay in the original, whatever the writer
//! edits across their place.

use super::*;

/// Intent: a wide edit across removed words leaves them for review.
#[test]
fn a_wide_edit_over_a_removal_keeps_the_writers_part() {
    // Format document: one edit from the first indent to the last.
    let base = "\\begin{itemize}\n\\item The big cat sat.\n\\item It left.\n\\item Night fell.\n\\end{itemize}\n";
    let seen = "\\begin{itemize}\n\\item The cat sat.\n\\item It left.\n\\item Night fell.\n\\end{itemize}\n";
    let formatted = "\\begin{itemize}\n  \\item The cat sat.\n  \\item It left.\n  \\item Night fell.\n\\end{itemize}\n";
    let from = seen.find("\\item").expect("the first item");
    let to = seen.find("\\item Night").expect("the last item");
    let format = Edit {
        range: from..to,
        insert: "  \\item The cat sat.\n  \\item It left.\n  ".into(),
    };
    let (based, _, run) = base_beside(base, seen, formatted, Some(vec![format]), None);
    assert_eq!(
        based,
        "\\begin{itemize}\n  \\item The big cat sat.\n  \\item It left.\n  \\item Night fell.\n\\end{itemize}\n"
    );
    // Typing on another line afterwards is the writer's too.
    let mut typing = Typing::new(&based, formatted, false);
    typing.run = run;
    let texts = keys(formatted, "It left.", "", " It came back.");
    assert_eq!(
        typing.typed(texts),
        "\\begin{itemize}\n  \\item The big cat sat.\n  \\item It left. It came back.\n  \\item Night fell.\n\\end{itemize}\n"
    );

    // A line pasted again with another of its words changed.
    let seen = "The cat sat. It was cold. Snow fell.\n";
    let text = "The cat sat. It was cold. Rain fell.\n";
    let pasted = Edit {
        range: 0..seen.len() - 1,
        insert: "The cat sat. It was cold. Rain fell.".into(),
    };
    assert_eq!(
        base_beside(
            "The big cat sat. It was cold. Snow fell.\n",
            seen,
            text,
            Some(vec![pasted]),
            None
        )
        .0,
        "The big cat sat. It was cold. Rain fell.\n"
    );
}

/// Intent: lines the writer pastes other text over and takes back with undo
/// keep the words removed from them in the original.
#[test]
fn lines_replaced_and_undone_keep_the_removed_words() {
    for (base, removed, pasted) in [
        (
            "The big cat sat.\nIt left, and we waited.\nSnow fell.\n",
            "big ",
            "A bird sang.\nThen it flew, and we ate.",
        ),
        (
            "我们用旧的方法训练模型。\n结果很好。\n后面还有。\n",
            "旧的",
            "本文的结果更好。",
        ),
    ] {
        let seen = base.replace(removed, "");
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

/// Intent: a sentence with removed words, deleted and brought back with undo,
/// keeps them in the original, in the source and in a Visual editor.
#[test]
fn a_sentence_deleted_and_undone_keeps_the_removed_words() {
    for (base, seen) in [
        ("The big cat sat.\n", "The cat sat.\n"),
        ("我们用旧的方法训练模型。\n", "我们用方法训练模型。\n"),
    ] {
        for buffer in [true, false] {
            let deleted_and_undone = steps(seen, ["\n", seen]);
            assert_eq!(typed(buffer, base, seen, deleted_and_undone), base);
        }
    }
}
