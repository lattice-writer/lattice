use super::*;

type ConflictDoneCallback =
    std::rc::Rc<std::cell::RefCell<Option<Box<dyn FnOnce(bool, &mut gpui::App)>>>>;

struct FinalizePromotedHunks<'a> {
    root: &'a std::path::Path,
    path: &'a str,
    editor: Option<&'a WeakEntity<EditorPanel>>,
    expected: &'a str,
    hunks: &'a [lattice_core::overleaf::LocalHunkInput],
    accepted_indices: &'a [usize],
    accepted_base_replacements: &'a [(usize, String)],
    updated_local_text: Option<&'a str>,
    sent_count: usize,
}

fn finalize_promoted_hunks(params: FinalizePromotedHunks<'_>, cx: &mut gpui::App) -> bool {
    let FinalizePromotedHunks {
        root,
        path,
        editor,
        expected,
        hunks,
        accepted_indices,
        accepted_base_replacements,
        updated_local_text,
        sent_count,
    } = params;
    // Verify the buffer/file did not change concurrently while promoting.
    let matches_expected = match editor.and_then(WeakEntity::upgrade) {
        Some(panel) => crate::history::review_mode::store::same_content(
            path,
            expected,
            &panel.read(cx).review_text(cx),
        ),
        None => lattice_core::project::read_file(root, path).is_ok_and(|disk| {
            crate::history::review_mode::store::same_content(path, expected, &normalize_lf(&disk))
        }),
    };
    if !matches_expected {
        crate::notices::error(
            t!("Could not move edits to Overleaf"),
            t!("The file changed while moving edits. Review the updated text and try again."),
            cx,
        );
        return false;
    }

    // Apply local text update FIRST via `take_overleaf_text` so it never echoes
    // back to Overleaf as a brand-new `Typed` edit, and record it with
    // `Source::Decision` before advancing bases so it is never attributed to
    // `Author::You` or `Author::Outside`.
    if let Some(next_text) = updated_local_text {
        let target = root.join(path);
        let drafted = lattice_editor::draft::locked_files(cx)
            .iter()
            .any(|locked| lattice_editor::write::same_file(locked, &target));
        if drafted {
            crate::notices::error(
                t!("Could not move edits to Overleaf"),
                t!(
                    "This file is currently locked by a timed draft. Wait for it to finish before moving edits to Overleaf."
                ),
                cx,
            );
            return false;
        }
        if let Some(panel) = editor.and_then(WeakEntity::upgrade) {
            let applied = panel.update(cx, |panel, cx| {
                panel.take_overleaf_text(next_text, false, cx)
            });
            if !applied {
                crate::notices::error(
                    t!("Could not move edits to Overleaf"),
                    t!("Moved edits to Overleaf, but the open editor could not be updated."),
                    cx,
                );
                return false;
            }
        } else {
            let permit = match lattice_editor::write::permit_files(root, vec![target], cx) {
                Ok(permit) => permit,
                Err(refusal) => {
                    crate::notices::error(
                        t!("Could not move edits to Overleaf"),
                        refusal.message(),
                        cx,
                    );
                    return false;
                }
            };
            if let Err(err) =
                lattice_editor::write::disk::write_text(&permit, root, path, next_text)
            {
                crate::notices::error(t!("Could not move edits to Overleaf"), err, cx);
                return false;
            }
        }
        if let Some(store) = crate::history::review_mode::store::try_store(cx) {
            store.update(cx, |store, cx| {
                store.observe_edit(
                    root,
                    path,
                    next_text,
                    crate::history::review_mode::store::Source::Decision,
                    None,
                    None,
                    cx,
                );
            });
        }
    }

    // Only advance the local base for the exact promoted hunks (never subset indices).
    if !accepted_indices.is_empty()
        && let Some(store) = crate::history::review_mode::store::try_store(cx)
    {
        let mut promoted_subset = Vec::with_capacity(accepted_indices.len());
        let mut remapped_reps = Vec::new();
        for (local_i, &orig_idx) in accepted_indices.iter().enumerate() {
            if let Some(hunk) = hunks.get(orig_idx) {
                promoted_subset.push(hunk.clone());
                if let Some((_, rep)) = accepted_base_replacements
                    .iter()
                    .find(|(ri, _)| *ri == orig_idx)
                {
                    remapped_reps.push((local_i, rep.clone()));
                }
            }
        }
        store.update(cx, |store, cx| {
            store.accept_promoted_hunks(root, path, &promoted_subset, &remapped_reps, cx);
        });
    }

    if sent_count > 0 {
        crate::notices::info(
            t!("Overleaf Review"),
            t!("Moved {0} edit(s) to Overleaf as suggestions", sent_count),
            cx,
        );
    } else if updated_local_text.is_some() {
        crate::notices::info(
            t!("Overleaf Review"),
            t!("Updated local text to match Overleaf"),
            cx,
        );
    }
    true
}

pub(super) fn resolve_snapshot_ids(
    snapshots: &[lattice_core::overleaf_rt::TrackedChange],
    live: &[lattice_core::overleaf_rt::TrackedChange],
) -> (Vec<String>, usize) {
    use lattice_core::overleaf_rt::tracked;
    let mut claimed = std::collections::HashSet::<String>::new();
    let mut resolved = Vec::new();
    let mut unmatched = 0usize;
    for snap in snapshots {
        if !tracked::is_provisional(snap) {
            if live.iter().any(|c| c.id == snap.id) && claimed.insert(snap.id.clone()) {
                resolved.push(snap.id.clone());
            } else {
                unmatched += 1;
            }
        }
    }
    for snap in snapshots {
        if !tracked::is_provisional(snap) {
            continue;
        }
        // If still provisional in `live`, keep its provisional id so
        // `accept_changes`/`reject_changes` queues a `PendingDecision`.
        if live.iter().any(|c| c.id == snap.id) && claimed.insert(snap.id.clone()) {
            resolved.push(snap.id.clone());
            continue;
        }
        let candidates: Vec<&lattice_core::overleaf_rt::TrackedChange> = live
            .iter()
            .filter(|c| {
                !tracked::is_provisional(c)
                    && !claimed.contains(&c.id)
                    && c.deletion == snap.deletion
                    && c.text == snap.text
                    && c.user_id == snap.user_id
                    && (c.position - snap.position).abs() <= 64
            })
            .collect();
        let chosen = if candidates.len() == 1 {
            Some(candidates[0])
        } else {
            let exact: Vec<&lattice_core::overleaf_rt::TrackedChange> = candidates
                .into_iter()
                .filter(|c| c.position == snap.position)
                .collect();
            (exact.len() == 1).then(|| exact[0])
        };
        if let Some(found) = chosen {
            claimed.insert(found.id.clone());
            resolved.push(found.id.clone());
        } else {
            unmatched += 1;
        }
    }
    (resolved, unmatched)
}

pub(super) fn normalize_lf(text: &str) -> String {
    if text.contains('\r') {
        text.replace("\r\n", "\n").replace('\r', "\n")
    } else {
        text.to_string()
    }
}

pub(super) struct PendingPromote {
    pub(super) path: String,
    pub(super) editor: Option<WeakEntity<EditorPanel>>,
    pub(super) agent_only: bool,
}

/// Promote files sequentially, re-reading fresh `(base, text, hunks)` for
/// each item right when it is popped so later files never push stale hunks.
pub(super) fn promote_file_queue(
    bridge: Entity<OverleafBridge>,
    token: (PathBuf, u64, String),
    queue: std::collections::VecDeque<PendingPromote>,
    require_sync_enabled: bool,
    on_complete: impl FnOnce(&mut gpui::App) + 'static,
    cx: &mut gpui::App,
) {
    let failed = std::rc::Rc::new(std::cell::Cell::new(false));
    promote_file_queue_checked(
        bridge,
        token,
        queue,
        require_sync_enabled,
        failed,
        on_complete,
        cx,
    );
}

pub(super) fn promote_file_queue_checked(
    bridge: Entity<OverleafBridge>,
    token: (PathBuf, u64, String),
    mut queue: std::collections::VecDeque<PendingPromote>,
    require_sync_enabled: bool,
    failed: std::rc::Rc<std::cell::Cell<bool>>,
    on_complete: impl FnOnce(&mut gpui::App) + 'static,
    cx: &mut gpui::App,
) {
    if !bridge.read(cx).matches_project_token(&token) {
        failed.set(true);
        on_complete(cx);
        return;
    }
    while let Some(item) = queue.pop_front() {
        let text = match item.editor.as_ref().and_then(WeakEntity::upgrade) {
            Some(open) => open.read(cx).review_text(cx),
            None => match lattice_core::project::read_file(&token.0, &item.path) {
                Ok(text) => normalize_lf(&text),
                Err(err) => {
                    crate::notices::error(t!("Could not move edits to Overleaf"), err, cx);
                    failed.set(true);
                    on_complete(cx);
                    return;
                }
            },
        };
        let Some((base, hunks)) =
            crate::history::review_mode::store::try_store(cx).and_then(|st| {
                let st = st.read(cx);
                let (base, mut hunks) = st.local_hunk_inputs(&token.0, &item.path, &text)?;
                if item.agent_only {
                    hunks.retain(|h| st.is_agent_hunk(&token.0, &item.path, h.from, h.to));
                }
                Some((base, hunks))
            })
        else {
            let still_unpromotable =
                crate::history::review_mode::store::try_store(cx).is_some_and(|st| {
                    let st = st.read(cx);
                    st.blocked(&token.0, &item.path).is_some()
                        || st.changes(&token.0).iter().any(|(p, _)| p == &item.path)
                });
            if still_unpromotable {
                crate::notices::error(
                    t!("Overleaf Review"),
                    t!("Accept or reject local changes in {0} first.", item.path),
                    cx,
                );
                failed.set(true);
                on_complete(cx);
                return;
            }
            continue;
        };
        if hunks.is_empty() {
            continue;
        }
        let next_bridge = bridge.clone();
        let next_token = token.clone();
        let next_failed = failed.clone();
        promote_with_conflict_prompt_then(
            bridge,
            token,
            item.path,
            item.editor,
            base,
            text,
            hunks,
            require_sync_enabled,
            move |ok, cx| {
                if !ok {
                    next_failed.set(true);
                    on_complete(cx);
                    return;
                }
                promote_file_queue_checked(
                    next_bridge,
                    next_token,
                    queue,
                    require_sync_enabled,
                    next_failed,
                    on_complete,
                    cx,
                );
            },
            cx,
        );
        return;
    }
    on_complete(cx);
}

/// Promote `hunks` to Overleaf suggestions, presenting a conflict resolution
/// dialog exposing all resolution choices when any hunk overlaps a co-author
/// suggestion or has diverged from Overleaf's copy.
#[allow(clippy::too_many_arguments)]
pub(super) fn promote_with_conflict_prompt(
    bridge: Entity<OverleafBridge>,
    token: (PathBuf, u64, String),
    path: String,
    editor: Option<WeakEntity<EditorPanel>>,
    base: String,
    text: String,
    hunks: Vec<lattice_core::overleaf::LocalHunkInput>,
    cx: &mut gpui::App,
) {
    promote_with_conflict_prompt_then(
        bridge,
        token,
        path,
        editor,
        base,
        text,
        hunks,
        true,
        |_, _| {},
        cx,
    );
}

#[allow(clippy::too_many_arguments)]
fn promote_with_conflict_prompt_then(
    bridge: Entity<OverleafBridge>,
    token: (PathBuf, u64, String),
    path: String,
    editor: Option<WeakEntity<EditorPanel>>,
    base: String,
    text: String,
    hunks: Vec<lattice_core::overleaf::LocalHunkInput>,
    require_sync_enabled: bool,
    on_done: impl FnOnce(bool, &mut gpui::App) + 'static,
    cx: &mut gpui::App,
) {
    use lattice_core::overleaf::{ConflictResolution, HunkSyncStatus, PromoteOutcome};
    let root = token.0.clone();
    let finish = |on_done: &ConflictDoneCallback, ok: bool, cx: &mut gpui::App| {
        if let Some(cb) = on_done.borrow_mut().take() {
            cb(ok, cx);
        }
    };
    let on_done_boxed: ConflictDoneCallback =
        std::rc::Rc::new(std::cell::RefCell::new(Some(Box::new(on_done))));
    let retry_bridge = bridge.clone();
    let retry_token = token.clone();
    let retry_path = path.clone();
    let retry_editor = editor.clone();
    let retry_base = base.clone();
    let retry_text = text.clone();
    let retry_hunks = hunks.clone();
    let clean_hunks = hunks.clone();
    bridge.update(cx, |bridge, cx| {
        bridge.promote_local_hunks(
            crate::overleaf::bridge::PromoteLocalHunksRequest {
                expected_token: token,
                path: path.clone(),
                base,
                current: text.clone(),
                hunks,
                resolution: None,
                require_sync_enabled,
            },
            move |outcome, cx| match outcome {
                Ok(PromoteOutcome::Promoted {
                    sent_count,
                    accepted_indices,
                    accepted_base_replacements,
                    updated_local_text,
                    ..
                }) => {
                    let ok = finalize_promoted_hunks(
                        FinalizePromotedHunks {
                            root: &root,
                            path: &path,
                            editor: editor.as_ref(),
                            expected: &text,
                            hunks: &clean_hunks,
                            accepted_indices: &accepted_indices,
                            accepted_base_replacements: &accepted_base_replacements,
                            updated_local_text: updated_local_text.as_deref(),
                            sent_count,
                        },
                        cx,
                    );
                    let no_remaining_hunks = ok && {
                        let check_text = updated_local_text.as_deref().unwrap_or(&text);
                        crate::history::review_mode::store::try_store(cx).is_none_or(|st| {
                            st.read(cx)
                                .local_hunk_inputs(&root, &path, check_text)
                                .is_none_or(|(_, remaining)| remaining.is_empty())
                        })
                    };
                    finish(&on_done_boxed, ok, cx);
                    no_remaining_hunks
                }
                Ok(PromoteOutcome::Conflicts { reports, .. }) => {
                    let overlaps = reports
                        .iter()
                        .filter(|r| {
                            matches!(r.status, HunkSyncStatus::OverlapsCoauthorSuggestion { .. })
                        })
                        .count();
                    let diverged = reports
                        .iter()
                        .filter(|r| matches!(r.status, HunkSyncStatus::DivergedFromRemote { .. }))
                        .count();
                    let body = if overlaps > 0 && diverged > 0 {
                        t!(
                            "{0} edit(s) overlap an open Overleaf suggestion and {1} diverged from Overleaf’s text. Choose how to resolve.",
                            overlaps,
                            diverged
                        )
                    } else if overlaps > 0 {
                        t!(
                            "{0} edit(s) overlap an open Overleaf suggestion (including co-author suggestions). Choose how to resolve.",
                            overlaps
                        )
                    } else {
                        t!(
                            "{0} edit(s) differ from Overleaf’s current text (or are already synced as plain text). Choose how to resolve.",
                            reports.len()
                        )
                    };
                    let on_cancel = on_done_boxed.clone();
                    let on_replaced = on_done_boxed.clone();
                    let cancel_bridge = retry_bridge.clone();
                    let cancel_token = retry_token.clone();
                    let cancel_path = retry_path.clone();
                    let replaced_bridge = retry_bridge.clone();
                    let replaced_token = retry_token.clone();
                    let replaced_path = retry_path.clone();
                    let run_resolution = move |resolution: ConflictResolution| {
                        let b = retry_bridge.clone();
                        let t_tok = retry_token.clone();
                        let r = t_tok.0.clone();
                        let p = retry_path.clone();
                        let e = retry_editor.clone();
                        let base_r = retry_base.clone();
                        let text_r = retry_text.clone();
                        let hunks_r = retry_hunks.clone();
                        let on_done_r = on_done_boxed.clone();
                        move |_: &mut Window, cx: &mut gpui::App| {
                            if !b.read(cx).matches_project_token(&t_tok) {
                                finish(&on_done_r, false, cx);
                                return;
                            }
                            // Re-validate text and base BEFORE mutating Overleaf.
                            let now_text = match e.as_ref().and_then(WeakEntity::upgrade) {
                                Some(panel) => Some(panel.read(cx).review_text(cx)),
                                None => lattice_core::project::read_file(&r, &p)
                                    .ok()
                                    .map(|t| normalize_lf(&t)),
                            };
                            let text_matches = now_text.as_deref().is_some_and(|now| {
                                crate::history::review_mode::store::same_content(&p, &text_r, now)
                            });
                            let base_matches = now_text.as_deref().is_some_and(|now| {
                                crate::history::review_mode::store::try_store(cx).is_some_and(
                                    |st| {
                                        st.read(cx)
                                            .local_hunk_inputs(&r, &p, now)
                                            .is_some_and(|(cur_base, _)| cur_base == base_r)
                                    },
                                )
                            });
                            if !text_matches || !base_matches {
                                b.update(cx, |bridge, cx| {
                                    bridge.cancel_promote(&t_tok, &p, cx);
                                });
                                crate::notices::error(
                                    t!("Could not move edits to Overleaf"),
                                    t!("The file changed while moving edits. Review the updated text and try again."),
                                    cx,
                                );
                                finish(&on_done_r, false, cx);
                                return;
                            }
                            let r_done = r.clone();
                            let p_done = p.clone();
                            let e_done = e.clone();
                            let expected = text_r.clone();
                            let hunks_done = hunks_r.clone();
                            let on_done_cb = on_done_r.clone();
                            b.update(cx, |bridge, cx| {
                                bridge.promote_local_hunks(
                                    crate::overleaf::bridge::PromoteLocalHunksRequest {
                                        expected_token: t_tok.clone(),
                                        path: p.clone(),
                                        base: base_r.clone(),
                                        current: text_r.clone(),
                                        hunks: hunks_r.clone(),
                                        resolution: Some(resolution),
                                        require_sync_enabled,
                                    },
                                    move |res, cx| {
                                        let (ok, no_remaining_hunks) = match res {
                                            Ok(PromoteOutcome::Promoted {
                                                sent_count,
                                                accepted_indices,
                                                accepted_base_replacements,
                                                updated_local_text,
                                                ..
                                            }) => {
                                                let ok = finalize_promoted_hunks(
                                                    FinalizePromotedHunks {
                                                        root: &r_done,
                                                        path: &p_done,
                                                        editor: e_done.as_ref(),
                                                        expected: &expected,
                                                        hunks: &hunks_done,
                                                        accepted_indices: &accepted_indices,
                                                        accepted_base_replacements:
                                                            &accepted_base_replacements,
                                                        updated_local_text: updated_local_text
                                                            .as_deref(),
                                                        sent_count,
                                                    },
                                                    cx,
                                                );
                                                let no_remaining = ok && {
                                                    let check_text = updated_local_text
                                                        .as_deref()
                                                        .unwrap_or(&expected);
                                                    crate::history::review_mode::store::try_store(
                                                        cx,
                                                    )
                                                    .is_none_or(|st| {
                                                        st.read(cx)
                                                            .local_hunk_inputs(
                                                                &r_done,
                                                                &p_done,
                                                                check_text,
                                                            )
                                                            .is_none_or(|(_, remaining)| {
                                                                remaining.is_empty()
                                                            })
                                                    })
                                                };
                                                (ok, no_remaining)
                                            }
                                            Ok(PromoteOutcome::Conflicts { .. }) => {
                                                crate::notices::error(
                                                    t!("Could not move edits to Overleaf"),
                                                    t!("The file changed while moving edits. Review the updated text and try again."),
                                                    cx,
                                                );
                                                (false, false)
                                            }
                                            Err(err) => {
                                                crate::notices::error(
                                                    t!("Could not move edits to Overleaf"),
                                                    err,
                                                    cx,
                                                );
                                                (false, false)
                                            }
                                        };
                                        finish(&on_done_cb, ok, cx);
                                        no_remaining_hunks
                                    },
                                    cx,
                                );
                            });
                        }
                    };
                    crate::confirm::ask(
                        crate::confirm::Confirm::new(t!("Resolve Overleaf Review conflict"))
                            .body(body)
                            .extra_action(
                                t!("Keep theirs"),
                                run_resolution(ConflictResolution::KeepTheirs),
                            )
                            .alternative(
                                t!("Keep both"),
                                run_resolution(ConflictResolution::KeepBoth),
                            )
                            .confirm_label(t!("Keep mine as suggestion"))
                            .on_confirm(run_resolution(ConflictResolution::KeepMineAsSuggestion))
                            .on_cancel(move |cx| {
                                cancel_bridge.update(cx, |bridge, cx| {
                                    bridge.cancel_promote(&cancel_token, &cancel_path, cx);
                                });
                                finish(&on_cancel, false, cx);
                            })
                            .on_replaced(move |cx| {
                                replaced_bridge.update(cx, |bridge, cx| {
                                    bridge.cancel_promote(&replaced_token, &replaced_path, cx);
                                });
                                finish(&on_replaced, false, cx);
                            }),
                        cx,
                    );
                    false
                }
                Err(err) => {
                    crate::notices::error(t!("Could not move edits to Overleaf"), err, cx);
                    finish(&on_done_boxed, false, cx);
                    false
                }
            },
            cx,
        );
    });
}
