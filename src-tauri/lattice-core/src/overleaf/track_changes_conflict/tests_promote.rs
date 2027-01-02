use super::analyze::suggestions_overlap_span;
use super::promote::build_promote_batches;
use super::tests::*;
use super::*;

#[test]
fn round2_precision_mapping_validation_and_coauthor_safety() {
    // H1: Unrelated remote edits on the same line must not swallow the hunk.
    let base = "Start foo middle bar end.\n";
    let current = "Start foo MIDDLE bar end.\n";
    let remote = "Start FOO middle bar END.\n";
    let h = LocalHunkInput {
        base_from: 10,
        base_to: 16,
        from: 10,
        to: 16,
        removed: "middle".into(),
        added: "MIDDLE".into(),
    };
    let r = analyze_hunks_against_remote(base, current, std::slice::from_ref(&h), remote, &[]);
    assert!(matches!(r[0].status, HunkSyncStatus::CleanToSend { .. }));

    // H2(a): Pure insertion before remote replacement stays CleanToSend.
    let b2 = "a b";
    let c2 = "a Xb";
    let ins = LocalHunkInput {
        base_from: 2,
        base_to: 2,
        from: 2,
        to: 3,
        removed: "".into(),
        added: "X".into(),
    };
    let r2 = analyze_hunks_against_remote(b2, c2, &[ins], "a B", &[]);
    assert!(matches!(r2[0].status, HunkSyncStatus::CleanToSend { remote_pos_utf16: 2 }));

    // H2(b): Non-empty span overlapping a remote replacement captures the replacement text.
    let b3 = "abcdef";
    let c3 = "abCDdef";
    let rep = LocalHunkInput {
        base_from: 2,
        base_to: 4,
        from: 2,
        to: 4,
        removed: "cd".into(),
        added: "CD".into(),
    };
    let r3 = analyze_hunks_against_remote(b3, c3, &[rep], "aBBdef", &[]);
    assert!(matches!(
        &r3[0].status,
        HunkSyncStatus::DivergedFromRemote { remote_slice, .. } if remote_slice == "BBd"
    ));

    // H4: OverlapsCoauthorSuggestion never emits untracked revert_plain_ops.
    let overlap_status = HunkSyncStatus::OverlapsCoauthorSuggestion {
        remote_pos_utf16: 10,
        remote_slice: "MIDDLE".into(),
        suggestions: vec![change("co", 10, "MIDDLE", false)],
        adjacent_remote_replace: false,
    };
    let plan =
        build_promote_ops(&overlap_status, &h, ConflictResolution::KeepMineAsSuggestion).unwrap();
    assert!(plan.revert_plain_ops.is_empty());

    // M12: Remote insert inside repeated words must not widen deletion to wipe "x ".
    let r_mid = analyze_hunks_against_remote(
        "the the end",
        "the end",
        &[LocalHunkInput {
            base_from: 0,
            base_to: 4,
            from: 0,
            to: 0,
            removed: "the ".into(),
            added: "".into(),
        }],
        "the x the end",
        &[],
    );
    assert!(!matches!(
        &r_mid[0].status,
        HunkSyncStatus::DivergedFromRemote { remote_slice, .. } if remote_slice.contains("x ")
    ));

    // M14: Negative and OOB positions are ignored safely.
    assert_eq!(
        overleaf_older_text_from_changes(
            "hello",
            &[change("neg", -5, "BAD", true), change("oob", 99, "EOF", true)]
        ),
        "hello"
    );
    assert!(suggestions_overlap_span(&[change("neg", -1, "h", false)], 0, 1).is_empty());
    // H3: Overlapping local hunks are rejected by validate_hunks.
    let o1 = LocalHunkInput {
        base_from: 0,
        base_to: 3,
        from: 0,
        to: 2,
        removed: "abc".into(),
        added: "XY".into(),
    };
    let o2 = LocalHunkInput {
        base_from: 2,
        base_to: 4,
        from: 1,
        to: 3,
        removed: "cd".into(),
        added: "YZ".into(),
    };
    assert!(validate_hunks("abcd", "XYZ", &[o1, o2]).is_err());

    // Round 3 H5: remote replacement containing local pure insertion must diverge.
    let ins_dup = LocalHunkInput {
        base_from: 2,
        base_to: 2,
        from: 2,
        to: 3,
        removed: "".into(),
        added: "X".into(),
    };
    let r_ins_dup = analyze_hunks_against_remote("a b", "a Xb", &[ins_dup], "a X", &[]);
    assert!(matches!(r_ins_dup[0].status, HunkSyncStatus::DivergedFromRemote { .. }));
    let ins_word = LocalHunkInput {
        base_from: 2,
        base_to: 2,
        from: 2,
        to: 5,
        removed: "".into(),
        added: "new".into(),
    };
    let r_ins_word = analyze_hunks_against_remote("a old", "a newold", &[ins_word], "a new", &[]);
    assert!(matches!(r_ins_word[0].status, HunkSyncStatus::DivergedFromRemote { .. }));

    // Round 3 M1: CleanToSend pure deletion + KeepBoth restores deleted text locally.
    let del_clean = LocalHunkInput {
        base_from: 6,
        base_to: 11,
        from: 6,
        to: 6,
        removed: "world".into(),
        added: "".into(),
    };
    let clean_status = HunkSyncStatus::CleanToSend { remote_pos_utf16: 6 };
    let keep_both =
        build_promote_ops(&clean_status, &del_clean, ConflictResolution::KeepBoth).unwrap();
    assert!(keep_both.tracked_ops.is_empty());
    assert_eq!(keep_both.local_result_text.as_deref(), Some("world"));
    let report = vec![HunkConflictReport { index: 0, status: clean_status }];
    assert_eq!(
        compute_local_text_after_resolution(
            "Hello .",
            &[del_clean],
            &report,
            ConflictResolution::KeepBoth
        )
        .as_deref(),
        Some("Hello world.")
    );

    // Round 4 H5-1: non-prefix containment, leading whitespace, and co-author overlap.
    let ins_x = LocalHunkInput {
        base_from: 2,
        base_to: 2,
        from: 2,
        to: 3,
        removed: "".into(),
        added: "X".into(),
    };
    let adj_div =
        analyze_hunks_against_remote("a b", "a Xb", std::slice::from_ref(&ins_x), "a Z X", &[]);
    assert!(matches!(
        adj_div[0].status,
        HunkSyncStatus::DivergedFromRemote { adjacent_remote_replace: true, .. }
    ));
    for res in [
        ConflictResolution::KeepMineAsSuggestion,
        ConflictResolution::KeepTheirs,
        ConflictResolution::KeepBoth,
    ] {
        assert!(build_promote_ops(&adj_div[0].status, &ins_x, res).is_err());
    }
    assert!(
        build_promote_ops(&adj_div[0].status, &ins_x, ConflictResolution::AcceptLocalOnly).is_ok()
    );

    let adj_ov = analyze_hunks_against_remote(
        "a b",
        "a Xb",
        std::slice::from_ref(&ins_x),
        "a YX",
        &[change("c1", 3, "X", false)],
    );
    assert!(matches!(
        adj_ov[0].status,
        HunkSyncStatus::OverlapsCoauthorSuggestion { adjacent_remote_replace: true, .. }
    ));
    assert!(build_promote_ops(&adj_ov[0].status, &ins_x, ConflictResolution::KeepMineAsSuggestion)
        .is_err());

    // Round 6 H-1: co-author replacement starting right at insertion offset 2
    // must still set `adjacent_remote_replace: true` and reject automated resolutions.
    let adj_ov_at_pos = analyze_hunks_against_remote(
        "a b",
        "a Xb",
        std::slice::from_ref(&ins_x),
        "a YX",
        &[change("d1", 2, "b", true), change("i1", 2, "YX", false)],
    );
    assert!(matches!(
        adj_ov_at_pos[0].status,
        HunkSyncStatus::OverlapsCoauthorSuggestion { adjacent_remote_replace: true, .. }
    ));
    for res in [
        ConflictResolution::KeepMineAsSuggestion,
        ConflictResolution::KeepTheirs,
        ConflictResolution::KeepBoth,
    ] {
        assert!(build_promote_ops(&adj_ov_at_pos[0].status, &ins_x, res).is_err());
    }

    // Normal (non-adjacent) pure-insertion conflict still allows resolutions.
    let normal_ins = LocalHunkInput {
        base_from: 2,
        base_to: 2,
        from: 2,
        to: 3,
        removed: "".into(),
        added: "X".into(),
    };
    let normal_div =
        analyze_hunks_against_remote("a b", "a Xb", std::slice::from_ref(&normal_ins), "a Yb", &[]);
    assert!(build_promote_ops(
        &normal_div[0].status,
        &normal_ins,
        ConflictResolution::KeepMineAsSuggestion
    )
    .is_ok());
    assert!(
        build_promote_ops(&normal_div[0].status, &normal_ins, ConflictResolution::KeepBoth).is_ok()
    );

    // Round 4 L1-1: unsorted co-located pure deletions keep forward order in local text.
    let del_unsorted = [
        LocalHunkInput {
            base_from: 3,
            base_to: 5,
            from: 1,
            to: 1,
            removed: "de".into(),
            added: "".into(),
        },
        LocalHunkInput {
            base_from: 1,
            base_to: 3,
            from: 1,
            to: 1,
            removed: "bc".into(),
            added: "".into(),
        },
    ];
    let del_reports = [
        HunkConflictReport {
            index: 0,
            status: HunkSyncStatus::CleanToSend { remote_pos_utf16: 3 },
        },
        HunkConflictReport {
            index: 1,
            status: HunkSyncStatus::CleanToSend { remote_pos_utf16: 1 },
        },
    ];
    assert_eq!(
        compute_local_text_after_resolution(
            "af",
            &del_unsorted,
            &del_reports,
            ConflictResolution::KeepBoth
        )
        .as_deref(),
        Some("abcdef")
    );
}

#[test]
fn step2_shift_matches_ordered_tuple_for_colocated_hunks() {
    // Case 1: unsorted co-located pure insertions (ASCII repeated newline token).
    let base = "a\nb";
    let current = "aX\n\nb";
    let remote = "a\n\nb!";
    let hunks = [
        LocalHunkInput {
            base_from: 1,
            base_to: 1,
            from: 2,
            to: 3,
            removed: "".into(),
            added: "\n".into(),
        },
        LocalHunkInput {
            base_from: 1,
            base_to: 1,
            from: 1,
            to: 2,
            removed: "".into(),
            added: "X".into(),
        },
    ];
    let reports = analyze_hunks_against_remote(base, current, &hunks, remote, &[]);
    let (rev, trk, _, _, _, _) =
        build_promote_batches(&reports, &hunks, ConflictResolution::KeepMineAsSuggestion, true)
            .unwrap();
    let mid = ot::apply_ops(remote, &rev).unwrap();
    let after = ot::apply_ops(&mid, &trk).unwrap();
    assert_eq!(after, "aX\n\nb!");

    // Case 2: non-BMP emoji before co-located pure insertions must never split surrogate pair.
    let e_base = "😀\nb";
    let e_current = "😀X\n\nb";
    let e_remote = "😀\n\nb!";
    let e_off = "😀".len();
    let e_hunks = [
        LocalHunkInput {
            base_from: e_off,
            base_to: e_off,
            from: e_off + 1,
            to: e_off + 2,
            removed: "".into(),
            added: "\n".into(),
        },
        LocalHunkInput {
            base_from: e_off,
            base_to: e_off,
            from: e_off,
            to: e_off + 1,
            removed: "".into(),
            added: "X".into(),
        },
    ];
    let e_reports = analyze_hunks_against_remote(e_base, e_current, &e_hunks, e_remote, &[]);
    let (e_rev, e_trk, _, _, _, _) =
        build_promote_batches(&e_reports, &e_hunks, ConflictResolution::KeepMineAsSuggestion, true)
            .unwrap();
    let e_mid = ot::apply_ops(e_remote, &e_rev).unwrap();
    let e_after = ot::apply_ops(&e_mid, &e_trk).unwrap();
    assert_eq!(e_after, "😀X\n\nb!");

    // Case 3: co-located AlreadySyncedPlain deletion (base_from=0) + CleanToSend insertion (base_from=1)
    // at remote_pos=0 do not overlap in remote coordinates (revert inserts "a" at 0; step-2 shifts "X" to 1).
    let d_base = "ab";
    let d_current = "Xb";
    let d_remote = "b";
    let d_hunks = [
        LocalHunkInput {
            base_from: 0,
            base_to: 1,
            from: 0,
            to: 0,
            removed: "a".into(),
            added: "".into(),
        },
        LocalHunkInput {
            base_from: 1,
            base_to: 1,
            from: 0,
            to: 1,
            removed: "".into(),
            added: "X".into(),
        },
    ];
    let d_reports = analyze_hunks_against_remote(d_base, d_current, &d_hunks, d_remote, &[]);
    let (d_rev, d_trk, _, _, _, _) =
        build_promote_batches(&d_reports, &d_hunks, ConflictResolution::KeepMineAsSuggestion, true)
            .expect("co-located revert-insert and clean-insert should shift cleanly");
    let d_mid = ot::apply_ops(d_remote, &d_rev).unwrap();
    assert_eq!(d_mid, "ab");
    let d_after = ot::apply_ops(&d_mid, &d_trk).unwrap();
    assert_eq!(d_after, "Xb");
}

#[test]
fn shrinking_earlier_already_synced_hunk_does_not_falsely_overlap() {
    let base = "alpha beta gamma";
    let current = "AL BETA gamma";
    let remote = "AL BETA gamma";
    let hunks = [
        LocalHunkInput {
            base_from: 0,
            base_to: 5,
            from: 0,
            to: 2,
            removed: "alpha".into(),
            added: "AL".into(),
        },
        LocalHunkInput {
            base_from: 6,
            base_to: 10,
            from: 3,
            to: 7,
            removed: "beta".into(),
            added: "BETA".into(),
        },
    ];
    let reports = analyze_hunks_against_remote(base, current, &hunks, remote, &[]);
    let (revert_batch, tracked_batch, _, _, accepted_indices, _) =
        build_promote_batches(&reports, &hunks, ConflictResolution::KeepMineAsSuggestion, true)
            .expect("non-overlapping remote spans should promote together");
    assert_eq!(accepted_indices.len(), 2);
    assert!(!revert_batch.is_empty());
    assert!(!tracked_batch.is_empty());
}

#[test]
fn repeated_token_shortcut_bails_out_when_another_hunk_touches_run() {
    // Case 1: insertion + pure insertion.
    let h1 = [
        LocalHunkInput {
            base_from: 1,
            base_to: 1,
            from: 1,
            to: 2,
            removed: "".into(),
            added: "\n".into(),
        },
        LocalHunkInput {
            base_from: 2,
            base_to: 2,
            from: 3,
            to: 4,
            removed: "".into(),
            added: "Z".into(),
        },
    ];
    let r1 = analyze_hunks_against_remote("a\n\nb", "a\n\nZ\nb", &h1, "a\n\n\nb!", &[]);
    assert!(
        matches!(r1[0].status, HunkSyncStatus::DivergedFromRemote { .. }),
        "unexpected status: {:?}",
        r1[0].status
    );

    // Case 2: insertion + replacement.
    let h2 = [
        LocalHunkInput {
            base_from: 0,
            base_to: 0,
            from: 0,
            to: 4,
            removed: "".into(),
            added: "foo ".into(),
        },
        LocalHunkInput {
            base_from: 4,
            base_to: 7,
            from: 8,
            to: 11,
            removed: "foo".into(),
            added: "BAR".into(),
        },
    ];
    let r2 = analyze_hunks_against_remote("foo foo x", "foo foo BAR x", &h2, "foo foo foo x!", &[]);
    assert!(
        matches!(r2[0].status, HunkSyncStatus::DivergedFromRemote { .. }),
        "unexpected status: {:?}",
        r2[0].status
    );

    // Case 3: deletion + replacement.
    let h3 = [
        LocalHunkInput {
            base_from: 0,
            base_to: 4,
            from: 0,
            to: 0,
            removed: "foo ".into(),
            added: "".into(),
        },
        LocalHunkInput {
            base_from: 4,
            base_to: 7,
            from: 0,
            to: 3,
            removed: "foo".into(),
            added: "BAR".into(),
        },
    ];
    let r3 = analyze_hunks_against_remote(
        "foo foo foo \nend",
        "BAR foo \nend",
        &h3,
        "foo foo \nend!",
        &[],
    );
    assert!(
        matches!(r3[0].status, HunkSyncStatus::DivergedFromRemote { .. }),
        "unexpected status: {:?}",
        r3[0].status
    );
}

#[test]
fn accept_local_only_skips_remote_overlap_check() {
    let hunks = [
        LocalHunkInput {
            base_from: 0,
            base_to: 2,
            from: 0,
            to: 1,
            removed: "ab".into(),
            added: "X".into(),
        },
        LocalHunkInput {
            base_from: 2,
            base_to: 4,
            from: 1,
            to: 2,
            removed: "cd".into(),
            added: "Y".into(),
        },
    ];
    let reports = [
        HunkConflictReport {
            index: 0,
            status: HunkSyncStatus::DivergedFromRemote {
                remote_pos_utf16: 0,
                remote_slice: "zzzz".into(),
                adjacent_remote_replace: false,
            },
        },
        HunkConflictReport {
            index: 1,
            status: HunkSyncStatus::DivergedFromRemote {
                remote_pos_utf16: 1,
                remote_slice: "zzz".into(),
                adjacent_remote_replace: false,
            },
        },
    ];
    let (_, _, _, sent, accepted, _) =
        build_promote_batches(&reports, &hunks, ConflictResolution::AcceptLocalOnly, false)
            .expect("AcceptLocalOnly should never fail remote overlap check");
    assert_eq!(sent, 0);
    assert_eq!(accepted.len(), 2);
}

#[test]
fn pure_insertion_after_remote_replacement_stays_clean_to_send() {
    let hunks = [LocalHunkInput {
        base_from: 5,
        base_to: 5,
        from: 5,
        to: 6,
        removed: "".into(),
        added: "X".into(),
    }];
    let reports =
        analyze_hunks_against_remote("hello world", "helloX world", &hunks, "HELLO world", &[]);
    assert_eq!(reports[0].status, HunkSyncStatus::CleanToSend { remote_pos_utf16: 5 });
    let (rev, trk, _, _, _, _) =
        build_promote_batches(&reports, &hunks, ConflictResolution::KeepMineAsSuggestion, true)
            .unwrap();
    let mid = ot::apply_ops("HELLO world", &rev).unwrap();
    let after = ot::apply_ops(&mid, &trk).unwrap();
    assert_eq!(after, "HELLOX world");
}

#[test]
fn pure_insertion_after_left_replacement_catches_duplicate_and_coauthor_conflicts() {
    // Case 1: "foo." -> "foo, bar." vs remote "FOO, bar."
    let hunks_1 = [LocalHunkInput {
        base_from: 3,
        base_to: 3,
        from: 3,
        to: 8,
        removed: "".into(),
        added: ", bar".into(),
    }];
    let reports_1 = analyze_hunks_against_remote("foo.", "foo, bar.", &hunks_1, "FOO, bar.", &[]);
    assert!(
        matches!(
            reports_1[0].status,
            HunkSyncStatus::DivergedFromRemote { adjacent_remote_replace: true, .. }
        ),
        "expected adjacent left-replace divergence, got {:?}",
        reports_1[0].status
    );

    // Case 2: "hello world" -> "helloX world" vs remote "HELLOX world"
    let hunks_2 = [LocalHunkInput {
        base_from: 5,
        base_to: 5,
        from: 5,
        to: 6,
        removed: "".into(),
        added: "X".into(),
    }];
    let reports_2 =
        analyze_hunks_against_remote("hello world", "helloX world", &hunks_2, "HELLOX world", &[]);
    assert!(
        matches!(
            reports_2[0].status,
            HunkSyncStatus::DivergedFromRemote { adjacent_remote_replace: true, .. }
        ),
        "expected adjacent left-replace divergence, got {:?}",
        reports_2[0].status
    );

    // Case 3: non-BMP emoji "😀" -> "😀X" vs remote "😁X"
    let hunks_3 = [LocalHunkInput {
        base_from: "😀".len(),
        base_to: "😀".len(),
        from: "😀".len(),
        to: "😀X".len(),
        removed: "".into(),
        added: "X".into(),
    }];
    let reports_3 = analyze_hunks_against_remote("😀", "😀X", &hunks_3, "😁X", &[]);
    assert!(
        matches!(
            reports_3[0].status,
            HunkSyncStatus::DivergedFromRemote { adjacent_remote_replace: true, .. }
        ),
        "expected adjacent left-replace divergence for emoji, got {:?}",
        reports_3[0].status
    );

    // Case 4: co-author replacement suggestion ending at insertion point
    let coauthor = [change("c1", 0, "HELLO", false)];
    let reports_4 = analyze_hunks_against_remote(
        "hello world",
        "helloX world",
        &hunks_2,
        "HELLO world",
        &coauthor,
    );
    assert!(
        matches!(
            &reports_4[0].status,
            HunkSyncStatus::OverlapsCoauthorSuggestion {
                remote_slice,
                adjacent_remote_replace: true,
                suggestions,
                ..
            } if remote_slice == "HELLO" && suggestions.len() == 1 && suggestions[0].id == "c1"
        ),
        "expected adjacent left-replace co-author overlap, got {:?}",
        reports_4[0].status
    );
}
