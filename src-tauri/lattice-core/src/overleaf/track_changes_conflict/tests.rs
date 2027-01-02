use super::*;

pub(super) fn change(id: &str, position: i64, text: &str, deletion: bool) -> TrackedChange {
    TrackedChange {
        id: id.into(),
        position,
        text: text.into(),
        deletion,
        user_id: Some("coauthor".into()),
        timestamp: None,
        hue: 120,
    }
}

#[test]
fn classifies_clean_plain_overlap_and_diverged_hunks() {
    let base = "Alpha beta gamma.\n";
    let current = "Alpha BETA gamma.\n";
    let hunk = LocalHunkInput {
        base_from: 6,
        base_to: 10,
        from: 6,
        to: 10,
        removed: "beta".into(),
        added: "BETA".into(),
    };

    let clean = analyze_hunks_against_remote(base, current, std::slice::from_ref(&hunk), base, &[]);
    assert!(matches!(clean[0].status, HunkSyncStatus::CleanToSend { remote_pos_utf16: 6 }));

    let plain =
        analyze_hunks_against_remote(base, current, std::slice::from_ref(&hunk), current, &[]);
    assert!(matches!(plain[0].status, HunkSyncStatus::AlreadySyncedPlain { remote_pos_utf16: 6 }));

    let overlap = analyze_hunks_against_remote(
        base,
        current,
        std::slice::from_ref(&hunk),
        "Alpha beta gamma.\n",
        &[change("c1", 6, "beta", false)],
    );
    assert!(matches!(
        &overlap[0].status,
        HunkSyncStatus::OverlapsCoauthorSuggestion { remote_slice, .. } if remote_slice == "beta"
    ));

    let diverged =
        analyze_hunks_against_remote(base, current, &[hunk], "Alpha OMEGA gamma.\n", &[]);
    assert!(matches!(
        &diverged[0].status,
        HunkSyncStatus::DivergedFromRemote { remote_slice, .. } if remote_slice == "OMEGA"
    ));
}

#[test]
fn handles_prefix_extension_repeated_words_and_pure_insertions() {
    // Prefix-extending edit already synced plain must NOT be CleanToSend.
    let base = "Hello world.";
    let current = "Hello there world.";
    let ext = LocalHunkInput {
        base_from: 0,
        base_to: 5,
        from: 0,
        to: 11,
        removed: "Hello".into(),
        added: "Hello there".into(),
    };
    let r = analyze_hunks_against_remote(base, current, &[ext], current, &[]);
    assert!(matches!(r[0].status, HunkSyncStatus::AlreadySyncedPlain { .. }));

    // Repeated-word deletion already synced plain must NOT delete the remaining word.
    let base_dup = "the the end";
    let cur_dup = "the end";
    let del = LocalHunkInput {
        base_from: 0,
        base_to: 4,
        from: 0,
        to: 0,
        removed: "the ".into(),
        added: "".into(),
    };
    let r_dup =
        analyze_hunks_against_remote(base_dup, cur_dup, std::slice::from_ref(&del), cur_dup, &[]);
    assert!(matches!(r_dup[0].status, HunkSyncStatus::AlreadySyncedPlain { .. }));
    // Even when another line differs on remote!
    let r_dup_other = analyze_hunks_against_remote(
        base_dup,
        cur_dup,
        std::slice::from_ref(&del),
        "the end!",
        &[],
    );
    assert!(matches!(r_dup_other[0].status, HunkSyncStatus::AlreadySyncedPlain { .. }));
    // Remote still holding both copies with an unrelated edit stays CleanToSend.
    let r_dup_clean = analyze_hunks_against_remote(
        base_dup,
        cur_dup,
        std::slice::from_ref(&del),
        "the the end!",
        &[],
    );
    assert!(matches!(r_dup_clean[0].status, HunkSyncStatus::CleanToSend { .. }));
    // Remote deleting both copies diverges.
    let r_dup_div =
        analyze_hunks_against_remote(base_dup, cur_dup, std::slice::from_ref(&del), "end!", &[]);
    assert!(matches!(r_dup_div[0].status, HunkSyncStatus::DivergedFromRemote { .. }));
    // Repeated-word deletion with overlapping co-author suggestion must NOT fall through to CleanToSend.
    let coauthor_sugg = change("s1", 0, "the ", false);
    let r_dup_sugg =
        analyze_hunks_against_remote(base_dup, cur_dup, &[del], "the end!", &[coauthor_sugg]);
    assert!(matches!(r_dup_sugg[0].status, HunkSyncStatus::OverlapsCoauthorSuggestion { .. }));
    // Two local deletions in a repeated run when remote only deleted one must NOT both be AlreadySyncedPlain.
    let del_two = [
        LocalHunkInput {
            base_from: 0,
            base_to: 4,
            from: 0,
            to: 0,
            removed: "the ".into(),
            added: "".into(),
        },
        LocalHunkInput {
            base_from: 4,
            base_to: 8,
            from: 0,
            to: 0,
            removed: "the ".into(),
            added: "".into(),
        },
    ];
    let r_del_two =
        analyze_hunks_against_remote("the the the end", "the end", &del_two, "the the end!", &[]);
    assert!(!r_del_two
        .iter()
        .all(|r| matches!(r.status, HunkSyncStatus::AlreadySyncedPlain { .. })));

    // Pure insertion matching baseline text when remote == base must be CleanToSend.
    let base_nl = "a\n\nb";
    let cur_nl = "a\n\n\nb";
    let ins = LocalHunkInput {
        base_from: 1,
        base_to: 1,
        from: 1,
        to: 2,
        removed: "".into(),
        added: "\n".into(),
    };
    let r_ins =
        analyze_hunks_against_remote(base_nl, cur_nl, std::slice::from_ref(&ins), base_nl, &[]);
    assert!(matches!(r_ins[0].status, HunkSyncStatus::CleanToSend { remote_pos_utf16: 1 }));
    // Repeated pure insertion already synced plain with an unrelated edit elsewhere.
    let r_ins_synced =
        analyze_hunks_against_remote(base_nl, cur_nl, std::slice::from_ref(&ins), "a\n\n\nb!", &[]);
    assert!(matches!(r_ins_synced[0].status, HunkSyncStatus::AlreadySyncedPlain { .. }));

    // Pure insertion into rewritten remote paragraph must be DivergedFromRemote.
    let r_div = analyze_hunks_against_remote(base_nl, cur_nl, &[ins], "COMPLETELY NEW", &[]);
    assert!(matches!(r_div[0].status, HunkSyncStatus::DivergedFromRemote { .. }));
}

#[test]
fn avoids_oversized_check_end_and_preceding_insertion_capture() {
    // Replacing 1 char with 500 chars must NOT collide with a suggestion at offset 100.
    let base = format!("x{}", "a".repeat(200));
    let added = "b".repeat(500);
    let current = format!("{added}{}", "a".repeat(200));
    let hunk =
        LocalHunkInput { base_from: 0, base_to: 1, from: 0, to: 500, removed: "x".into(), added };
    let r = analyze_hunks_against_remote(
        &base,
        &current,
        &[hunk],
        &base,
        &[change("far", 100, "aaa", false)],
    );
    assert!(matches!(r[0].status, HunkSyncStatus::CleanToSend { remote_pos_utf16: 0 }));

    // Preceding pure remote insert must shift a non-empty hunk start right cleanly.
    let base2 = "Alpha beta";
    let cur2 = "Alpha BETA";
    let h2 = LocalHunkInput {
        base_from: 6,
        base_to: 10,
        from: 6,
        to: 10,
        removed: "beta".into(),
        added: "BETA".into(),
    };
    let r2 = analyze_hunks_against_remote(base2, cur2, &[h2], "Alpha NEW beta", &[]);
    assert!(matches!(r2[0].status, HunkSyncStatus::CleanToSend { remote_pos_utf16: 10 }));
}

#[test]
fn handles_utf16_offsets_and_coauthor_deletions() {
    let base = "实验 😀 old.\n";
    let current = "实验 😀 new.\n";
    // "实验 😀 " = 2 + 1 + 2 + 1 = 6 UTF-16 units, 12 UTF-8 bytes.
    let byte_start = base.find("old").unwrap();
    let hunk = LocalHunkInput {
        base_from: byte_start,
        base_to: byte_start + 3,
        from: byte_start,
        to: byte_start + 3,
        removed: "old".into(),
        added: "new".into(),
    };
    let reports = analyze_hunks_against_remote(
        base,
        current,
        std::slice::from_ref(&hunk),
        base,
        &[change("d1", 6, "old", true)],
    );
    assert!(matches!(
        &reports[0].status,
        HunkSyncStatus::OverlapsCoauthorSuggestion { remote_pos_utf16: 6, remote_slice, .. }
        if remote_slice == "old"
    ));

    let plan = build_promote_ops(&reports[0].status, &hunk, ConflictResolution::KeepBoth).unwrap();
    assert_eq!(plan.tracked_ops.len(), 1);
    assert_eq!(plan.tracked_ops[0].p, 9);
    assert_eq!(plan.tracked_ops[0].i.as_deref(), Some("new"));
    assert_eq!(plan.local_result_text.as_deref(), Some("oldnew"));
}

#[test]
fn already_synced_plain_builds_two_step_revert_and_no_dup_keep_both() {
    let hunk = LocalHunkInput {
        base_from: 0,
        base_to: 3,
        from: 0,
        to: 6,
        removed: "old".into(),
        added: "longer".into(),
    };
    let status = HunkSyncStatus::AlreadySyncedPlain { remote_pos_utf16: 0 };
    let mine = build_promote_ops(&status, &hunk, ConflictResolution::KeepMineAsSuggestion).unwrap();
    assert_eq!(mine.revert_plain_ops.len(), 2);
    assert_eq!(mine.tracked_ops.len(), 2);
    assert_eq!(mine.revert_plain_ops[0].d.as_deref(), Some("longer"));
    assert_eq!(mine.revert_plain_ops[1].i.as_deref(), Some("old"));
    assert_eq!(mine.tracked_ops[0].d.as_deref(), Some("old"));
    assert_eq!(mine.tracked_ops[1].i.as_deref(), Some("longer"));

    let both = build_promote_ops(&status, &hunk, ConflictResolution::KeepBoth).unwrap();
    assert!(both.tracked_ops.is_empty());
    assert!(both.revert_plain_ops.is_empty());

    let theirs = build_promote_ops(&status, &hunk, ConflictResolution::KeepTheirs).unwrap();
    assert_eq!(theirs.local_result_text, None);
}

#[test]
fn computes_local_text_for_keep_theirs_and_keep_both_symmetrically() {
    let current = "Alpha BETA gamma OMEGA delta.";
    let hunks = vec![
        LocalHunkInput {
            base_from: 6,
            base_to: 10,
            from: 6,
            to: 10,
            removed: "beta".into(),
            added: "BETA".into(),
        },
        LocalHunkInput {
            base_from: 17,
            base_to: 22,
            from: 17,
            to: 22,
            removed: "omega".into(),
            added: "OMEGA".into(),
        },
    ];
    let reports = vec![
        HunkConflictReport {
            index: 0,
            status: HunkSyncStatus::OverlapsCoauthorSuggestion {
                remote_pos_utf16: 6,
                remote_slice: "CO".into(),
                suggestions: vec![change("c1", 6, "CO", false)],
                adjacent_remote_replace: false,
            },
        },
        HunkConflictReport {
            index: 1,
            status: HunkSyncStatus::DivergedFromRemote {
                remote_pos_utf16: 17,
                remote_slice: "THEIRS".into(),
                adjacent_remote_replace: false,
            },
        },
    ];

    assert_eq!(
        compute_local_text_after_resolution(
            current,
            &hunks,
            &reports,
            ConflictResolution::KeepTheirs
        )
        .as_deref(),
        Some("Alpha CO gamma THEIRS delta.")
    );
    assert_eq!(
        compute_local_text_after_resolution(
            current,
            &hunks,
            &reports,
            ConflictResolution::KeepBoth
        )
        .as_deref(),
        Some("Alpha COBETA gamma THEIRSOMEGA delta.")
    );
    assert_eq!(
        compute_local_text_after_resolution(
            current,
            &hunks,
            &reports,
            ConflictResolution::KeepMineAsSuggestion
        ),
        None
    );
}

#[test]
fn reconstructs_older_text_preserving_colocated_deletions_and_utf16_safety() {
    let current = "实验 😀 new end.";
    // "实验 😀 " = 6 UTF-16 units. "new" sits at 6..9.
    let changes = vec![
        change("ins", 6, "new", false),
        change("del1", 6, "first ", true),
        change("del2", 6, "second", true),
        // Low surrogate of 😀 sits at index 4; must not split.
        change("mid-surrogate", 4, "BAD", true),
        // Stale insertion does not match "end." at 10; must be ignored.
        change("stale", 10, "NOPE", false),
    ];
    assert_eq!(overleaf_older_text_from_changes(current, &changes), "实验 😀 first second end.");
}
