use super::*;

/// The ask keeps accept and reject as they are: each change is its own
/// stretch of the two texts, so putting them all back gives the base.
#[test]
fn changes_never_touch_and_rejecting_them_all_gives_the_base_back() {
    const SEED: u64 = 0x1a77_ba5e;
    const WORDS: [&str; 8] = ["the ", "cat", " ", "\n", "新", "法。", "\\emph{x} ", "."];
    // SplitMix64, so a failing case comes back from its seed alone.
    let mut state = SEED;
    let mut below = move |bound: usize| {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) % bound as u64) as usize
    };
    for case in 0..20_000 {
        let base: Vec<&str> = (0..below(60)).map(|_| WORDS[below(8)]).collect();
        let mut current = String::new();
        for word in &base {
            match below(8) {
                0 => {}
                1 => current.push_str(WORDS[below(8)]),
                2 => {
                    current.push_str(word);
                    current.push_str(WORDS[below(8)]);
                }
                _ => current.push_str(word),
            }
        }
        let base = base.concat();
        let found = hunks(&base, &current);
        assert!(
            found
                .windows(2)
                .all(|pair| pair[0].to < pair[1].from && pair[0].base_to < pair[1].base_from),
            "seed {SEED:#x} case {case}: changes touch, {base:?} -> {current:?}: {found:?}"
        );
        assert_eq!(
            apply(
                &current,
                &found
                    .iter()
                    .map(|hunk| reject_edit(&base, hunk))
                    .collect::<Vec<_>>()
            ),
            base,
            "seed {SEED:#x} case {case}: {current:?}"
        );
    }
}

/// The ask: with five changes, five presses of next go through them in
/// turn and the sixth is back at the first, the caret resting at the
/// start of each with nothing selected.
#[test]
fn next_goes_through_every_change_before_any_comes_round_again() {
    const SEED: u64 = 0x1a77_57e9;
    const WORDS: [&str; 8] = ["the ", "cat", " ", "\n", "新", "法。", "\\emph{x} ", "."];
    // SplitMix64, so a failing case comes back from its seed alone.
    let mut state = SEED;
    let mut below = move |bound: usize| {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) % bound as u64) as usize
    };
    for case in 0..3_000 {
        let base: Vec<&str> = (0..below(60)).map(|_| WORDS[below(8)]).collect();
        let mut current = String::new();
        for word in &base {
            match below(8) {
                0 => {}
                1 => current.push_str(WORDS[below(8)]),
                2 => {
                    current.push_str(word);
                    current.push_str(WORDS[below(8)]);
                }
                _ => current.push_str(word),
            }
        }
        let base = base.concat();
        let found = hunks(&base, &current);
        if found.is_empty() {
            continue;
        }
        // Where the writer's caret and selection happen to be at first.
        let at: Vec<usize> = (0..=current.len())
            .filter(|&at| current.is_char_boundary(at))
            .collect();
        for forward in [true, false] {
            let tail = below(at.len());
            let mut head = at[tail];
            let mut selection = head..at[tail + below(at.len() - tail)];
            let mut visited = Vec::new();
            for _ in 0..=found.len() {
                let index =
                    step_from(&found, selection.clone(), head, forward).expect("a change to go to");
                head = found[index].from;
                selection = head..head;
                assert_eq!(
                    hunk_at(&found, head, false),
                    Some(index),
                    "seed {SEED:#x} case {case}: the change gone to is the current one, \
                     {base:?} -> {current:?}"
                );
                visited.push(index);
            }
            let turn = |k: usize| {
                let shift = if forward {
                    k
                } else {
                    found.len() * (k / found.len() + 1) - k
                };
                (visited[0] + shift) % found.len()
            };
            assert_eq!(
                visited,
                (0..=found.len()).map(turn).collect::<Vec<_>>(),
                "seed {SEED:#x} case {case}: {base:?} -> {current:?}"
            );
        }
    }
}

/// The ask accepts and rejects changes one card at a time, and a card on a
/// block takes several: accepting some must give the same base as the text
/// with all the others put back.
#[test]
fn accepting_some_changes_is_the_text_with_the_others_rejected() {
    const SEED: u64 = 0x1a77_acce;
    const WORDS: [&str; 8] = ["the ", "cat", " ", "\n", "新", "法。", "**", "- "];
    // SplitMix64, so a failing case comes back from its seed alone.
    let mut state = SEED;
    let mut below = move |bound: usize| {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) % bound as u64) as usize
    };
    for case in 0..20_000 {
        let base: String = (0..below(40)).map(|_| WORDS[below(8)]).collect();
        let current: String = (0..below(40)).map(|_| WORDS[below(8)]).collect();
        let (accepted, others): (Vec<Hunk>, Vec<Hunk>) = hunks(&base, &current)
            .into_iter()
            .partition(|_| below(2) == 0);
        let rejects: Vec<Edit> = others.iter().map(|hunk| reject_edit(&base, hunk)).collect();
        assert_eq!(
            accepted_base_of(&base, &current, &accepted),
            apply(&current, &rejects),
            "seed {SEED:#x} case {case}: {base:?} -> {current:?}, accepting {accepted:?}"
        );
    }
}
