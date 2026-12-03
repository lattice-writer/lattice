use super::*;

const MARKED: &str = "Intro.\n<<<<<<< This Mac\nThe result never holds.\n||||||| Last sync\nThe result holds.\n=======\nThe result holds always.\n>>>>>>> Overleaf\nEnd.\n";

fn apply(text: &str, choice: ConflictChoice) -> String {
    let hunk = conflict_hunks(text).remove(0);
    let (range, insert) = spot_edit(text, &hunk, choice);
    format!("{}{insert}{}", &text[..range.start], &text[range.end..])
}

#[test]
fn keeps_each_side_never_the_last_synced_text() {
    assert_eq!(
        apply(MARKED, ConflictChoice::Ours),
        "Intro.\nThe result never holds.\nEnd.\n"
    );
    assert_eq!(
        apply(MARKED, ConflictChoice::Theirs),
        "Intro.\nThe result holds always.\nEnd.\n"
    );
    assert_eq!(
        apply(MARKED, ConflictChoice::Both),
        "Intro.\nThe result never holds.\nThe result holds always.\nEnd.\n"
    );
}

#[test]
fn removes_a_spot_whose_kept_side_is_empty_line_break_and_all() {
    let text = "a\n<<<<<<< This Mac\n=======\ngone\n>>>>>>> Overleaf\nb";
    assert_eq!(apply(text, ConflictChoice::Ours), "a\nb");
    let last = "a\n<<<<<<< This Mac\nmine\n=======\ntheirs\n>>>>>>> Overleaf";
    assert_eq!(apply(last, ConflictChoice::Theirs), "a\ntheirs");
}

#[test]
fn reads_each_marker_and_only_markers() {
    assert!(marker("<<<<<<< This Mac") == Some(Section::Ours));
    assert!(marker("||||||| Last sync") == Some(Section::Base));
    assert!(marker("=======") == Some(Section::Theirs));
    assert!(marker(">>>>>>> Overleaf") == Some(Section::End));
    assert!(marker("========").is_none());
    assert!(marker("text").is_none());
}

const TWO: &str = "a\n<<<<<<< This Mac\nmine\n||||||| Last sync\nold\nolder\n=======\ntheirs\n>>>>>>> Overleaf\nb\n<<<<<<< HEAD\n=======\nfeature line\n>>>>>>> feature\n";

#[test]
fn reads_each_spots_marker_rows_and_names() {
    assert_eq!(
        conflict_spots(TWO),
        vec![
            Spot {
                start: 1,
                base: Some(3),
                middle: 6,
                end: 8,
                ours: "This Mac".into(),
                base_name: "Last sync".into(),
                theirs: "Overleaf".into(),
            },
            Spot {
                start: 10,
                base: None,
                middle: 11,
                end: 13,
                ours: "HEAD".into(),
                base_name: String::new(),
                theirs: "feature".into(),
            },
        ]
    );
    assert!(conflict_spots("a\n<<<<<<< ours\nmine\n=======\ntheirs\nb").is_empty());
}

#[test]
fn folds_markers_into_headers_and_the_base_away_until_opened() {
    let lines: Vec<&str> = TWO.split('\n').collect();
    let len = |row: u32| lines[row as usize].len() as u32;
    let spot = &conflict_spots(TWO)[0];
    let p = Point::new;
    assert_eq!(
        fold_plan(spot, false, len),
        vec![
            (p(1, 0)..p(1, 16), Piece::OursHeader),
            (p(2, 4)..p(5, 5), Piece::Hidden),
            (p(6, 0)..p(6, 7), Piece::TheirsHeader),
            (p(7, 6)..p(8, 16), Piece::Hidden),
        ]
    );
    assert_eq!(
        fold_plan(spot, true, len)[1],
        (p(3, 0)..p(3, 17), Piece::BaseHeader)
    );
    let empty_ours = &conflict_spots(TWO)[1];
    assert_eq!(
        fold_plan(empty_ours, false, len),
        vec![
            (p(10, 0)..p(10, 12), Piece::OursHeader),
            (p(11, 0)..p(11, 7), Piece::TheirsHeader),
            (p(12, 12)..p(13, 15), Piece::Hidden),
        ]
    );
}

#[test]
fn tints_each_side_and_the_open_base_only() {
    let spot = &conflict_spots(TWO)[0];
    assert_eq!(
        row_tones(spot, false),
        vec![
            (1, Tone::OursHeader),
            (2, Tone::Ours),
            (6, Tone::TheirsHeader),
            (7, Tone::Theirs),
        ]
    );
    assert_eq!(
        row_tones(spot, true),
        vec![
            (1, Tone::OursHeader),
            (2, Tone::Ours),
            (3, Tone::BaseHeader),
            (4, Tone::Base),
            (5, Tone::Base),
            (6, Tone::TheirsHeader),
            (7, Tone::Theirs),
        ]
    );
}

#[test]
fn guards_each_marker_run_with_the_line_breaks_around_it() {
    let lines: Vec<&str> = TWO.split('\n').collect();
    let len = |row: u32| lines[row as usize].len() as u32;
    let last = (lines.len() - 1) as u32;
    let spots = conflict_spots(TWO);
    let p = Point::new;
    let (l, r) = (Bias::Left, Bias::Right);
    let closed = guard_ranges(&spots, &[false, false], len, last);
    assert_eq!(
        closed[0],
        vec![
            (p(0, 1)..p(2, 0), r, l),
            (p(2, 4)..p(7, 0), r, l),
            (p(7, 6)..p(9, 0), r, l),
        ]
    );
    // The second spot's empty side makes one run of its start and
    // middle markers; its end marker is the file's last line.
    assert_eq!(
        closed[1],
        vec![(p(9, 1)..p(12, 0), r, l), (p(12, 12)..p(14, 0), r, l)]
    );
    let open = guard_ranges(&spots, &[true, false], len, last);
    assert_eq!(
        open[0],
        vec![
            (p(0, 1)..p(2, 0), r, l),
            (p(2, 4)..p(4, 0), r, l),
            (p(5, 5)..p(7, 0), r, l),
            (p(7, 6)..p(9, 0), r, l),
        ]
    );
    let back_to_back = "<<<<<<< a\nx\n=======\ny\n>>>>>>> b\n<<<<<<< a\n=======\n>>>>>>> b";
    let lines: Vec<&str> = back_to_back.split('\n').collect();
    let len = |row: u32| lines[row as usize].len() as u32;
    let spots = conflict_spots(back_to_back);
    let guards = guard_ranges(&spots, &[false, false], len, 7);
    assert_eq!(guards[0][0], (p(0, 0)..p(1, 0), l, l));
    assert_eq!(guards[1], vec![(p(5, 0)..p(7, 9), l, r)]);
}

#[test]
fn restores_markers_an_edit_took_but_not_a_whole_spot() {
    let recorded = [
        "\n<<<<<<< This Mac\n",
        "\n=======\n",
        "\n>>>>>>> Overleaf\n",
    ];
    let now = |texts: [&str; 3]| texts.map(String::from).to_vec();
    let joined = now(["\n<<<<<<< This Mac", "\n=======\n", "\n>>>>>>> Overleaf\n"]);
    assert_eq!(damaged_to_restore(&recorded, &joined), vec![0]);
    assert!(damaged_to_restore(&recorded, &now(recorded)).is_empty());
    assert!(damaged_to_restore(&recorded, &now(["\n", "", ""])).is_empty());
}

#[test]
fn reads_marker_lines_as_whole_until_one_is_joined_or_taken() {
    let lines = vec![
        ("<<<<<<< This Mac".to_string(), 1),
        ("=======".to_string(), 2),
    ];
    assert!(lines_intact(
        &lines,
        "<<<<<<< This Mac\na\n=======\nb\n=======\n"
    ));
    assert!(!lines_intact(
        &lines,
        "<<<<<<< This Maca\n=======\nb\n=======\n"
    ));
    assert!(!lines_intact(&lines, "<<<<<<< This Mac\na\n=======\nb\n"));
}

#[test]
fn every_fold_leaves_the_text_diff3() {
    // Folds change only what is drawn; each choice is the one edit.
    let spot = &conflict_spots(TWO)[0];
    let lines: Vec<&str> = TWO.split('\n').collect();
    let len = |row: u32| lines[row as usize].len() as u32;
    for (range, _) in fold_plan(spot, false, len) {
        assert!(range.start <= range.end);
        assert!(range.end.row <= spot.end);
    }
    assert_eq!(apply(TWO, ConflictChoice::Theirs).matches(START).count(), 1);
}
