use super::*;

/// Build OT operations to promote one classified hunk according to `resolution`.
pub fn build_promote_ops(
    status: &HunkSyncStatus, hunk: &LocalHunkInput, resolution: ConflictResolution,
) -> Result<PromotePlan, String> {
    let pos = status.remote_pos();
    if resolution != ConflictResolution::AcceptLocalOnly {
        let adjacent = matches!(
            status,
            HunkSyncStatus::DivergedFromRemote { adjacent_remote_replace: true, .. }
                | HunkSyncStatus::OverlapsCoauthorSuggestion { adjacent_remote_replace: true, .. }
        );
        if adjacent {
            return Err(
                "Overleaf replaced text next to this edit; sync or merge this file manually before moving this edit to Overleaf."
                    .to_string(),
            );
        }
    }
    match resolution {
        ConflictResolution::AcceptLocalOnly => {
            Ok(PromotePlan { accept_local_hunk: true, ..PromotePlan::default() })
        }
        ConflictResolution::KeepTheirs => match status {
            HunkSyncStatus::AlreadySyncedPlain { .. } => Ok(PromotePlan {
                local_result_text: None,
                accept_local_hunk: true,
                ..PromotePlan::default()
            }),
            HunkSyncStatus::DivergedFromRemote { remote_slice, .. }
            | HunkSyncStatus::OverlapsCoauthorSuggestion { remote_slice, .. } => Ok(PromotePlan {
                local_result_text: Some(remote_slice.clone()),
                accept_local_hunk: true,
                ..PromotePlan::default()
            }),
            HunkSyncStatus::CleanToSend { .. } => Ok(PromotePlan {
                local_result_text: Some(hunk.removed.clone()),
                accept_local_hunk: true,
                ..PromotePlan::default()
            }),
        },
        ConflictResolution::KeepBoth => match status {
            HunkSyncStatus::AlreadySyncedPlain { .. } => Ok(PromotePlan {
                // Already present verbatim on Overleaf; avoid duplicating it.
                accept_local_hunk: true,
                ..PromotePlan::default()
            }),
            HunkSyncStatus::DivergedFromRemote { remote_slice, .. }
            | HunkSyncStatus::OverlapsCoauthorSuggestion { remote_slice, .. } => {
                if hunk.added.is_empty() {
                    return Ok(PromotePlan {
                        local_result_text: Some(remote_slice.clone()),
                        accept_local_hunk: true,
                        ..PromotePlan::default()
                    });
                }
                let insert_at = pos + utf16_len(remote_slice);
                Ok(PromotePlan {
                    tracked_ops: vec![OtOp {
                        p: insert_at,
                        i: Some(hunk.added.clone()),
                        d: None,
                        u: None,
                    }],
                    local_result_text: Some(format!("{remote_slice}{}", hunk.added)),
                    accept_local_hunk: true,
                    ..PromotePlan::default()
                })
            }
            HunkSyncStatus::CleanToSend { .. } => {
                if hunk.added.is_empty() {
                    return Ok(PromotePlan {
                        local_result_text: Some(hunk.removed.clone()),
                        accept_local_hunk: true,
                        ..PromotePlan::default()
                    });
                }
                let insert_at = pos + utf16_len(&hunk.removed);
                Ok(PromotePlan {
                    tracked_ops: vec![OtOp {
                        p: insert_at,
                        i: Some(hunk.added.clone()),
                        d: None,
                        u: None,
                    }],
                    local_result_text: Some(format!("{}{}", hunk.removed, hunk.added)),
                    accept_local_hunk: true,
                    ..PromotePlan::default()
                })
            }
        },
        ConflictResolution::KeepMineAsSuggestion => match status {
            HunkSyncStatus::AlreadySyncedPlain { .. } => {
                // Step 1: revert plain text untracked. Step 2: reapply with `meta.tc`.
                let revert_plain_ops = tracked_replace_ops(pos, &hunk.added, &hunk.removed);
                let tracked_ops = tracked_replace_ops(pos, &hunk.removed, &hunk.added);
                Ok(PromotePlan {
                    revert_plain_ops,
                    tracked_ops,
                    accept_local_hunk: true,
                    ..PromotePlan::default()
                })
            }
            HunkSyncStatus::DivergedFromRemote { remote_slice, .. } => {
                if !hunk.added.is_empty() && remote_slice == &hunk.added {
                    let revert_plain_ops = tracked_replace_ops(pos, &hunk.added, &hunk.removed);
                    let tracked_ops = tracked_replace_ops(pos, &hunk.removed, &hunk.added);
                    Ok(PromotePlan {
                        revert_plain_ops,
                        tracked_ops,
                        accept_local_hunk: true,
                        ..PromotePlan::default()
                    })
                } else {
                    Ok(PromotePlan {
                        tracked_ops: tracked_replace_ops(pos, remote_slice, &hunk.added),
                        accept_local_hunk: true,
                        ..PromotePlan::default()
                    })
                }
            }
            HunkSyncStatus::OverlapsCoauthorSuggestion { remote_slice, .. } => Ok(PromotePlan {
                // Never run an untracked revert over an open co-author suggestion.
                tracked_ops: tracked_replace_ops(pos, remote_slice, &hunk.added),
                accept_local_hunk: true,
                ..PromotePlan::default()
            }),
            HunkSyncStatus::CleanToSend { .. } => Ok(PromotePlan {
                tracked_ops: tracked_replace_ops(pos, &hunk.removed, &hunk.added),
                accept_local_hunk: true,
                ..PromotePlan::default()
            }),
        },
    }
}

fn tracked_replace_ops(pos: usize, remove: &str, add: &str) -> Vec<OtOp> {
    let mut ops = Vec::new();
    if !remove.is_empty() {
        ops.push(OtOp { p: pos, i: None, d: Some(remove.to_string()), u: None });
    }
    if !add.is_empty() {
        ops.push(OtOp { p: pos, i: Some(add.to_string()), d: None, u: None });
    }
    ops
}

fn ops_net_utf16_delta(ops: &[OtOp]) -> isize {
    ops.iter().fold(0isize, |acc, op| {
        let ins = op.i.as_deref().map_or(0isize, |s| utf16_len(s) as isize);
        let del = op.d.as_deref().map_or(0isize, |s| utf16_len(s) as isize);
        acc + ins - del
    })
}

/// Check conflicts for `path` by joining it over a short-lived realtime channel.
pub fn check_file_review_conflicts(
    config_dir: &Path, root: &Path, path: &str, base: &str, current: &str, hunks: &[LocalHunkInput],
) -> Result<(String, String, Vec<HunkConflictReport>), String> {
    validate_hunks(base, current, hunks)?;
    let norm_path = normalize_doc_path(path);
    let remote = Remote::open(config_dir, root)?;
    if remote.state.paused {
        return Err(
            "Syncing is paused for this project. Resume it in Settings → Overleaf.".to_string()
        );
    }
    if remote.state.sync_via == crate::overleaf::link::SyncVia::Git {
        return Err("Overleaf Review sync isn’t available with Git bridge sync.".to_string());
    }
    let (client, _events) = connect_channel(&remote)?;
    let client = ChannelGuard(client);
    let doc_id = client
        .project()
        .docs
        .iter()
        .find(|doc| doc.path == norm_path)
        .map(|doc| doc.id.clone())
        .ok_or_else(|| format!("\"{path}\" is not an editable Overleaf document."))?;
    let joined = rt::block_on(client.join_doc(&doc_id, None))?;
    let reports = analyze_hunks_against_remote(base, current, hunks, &joined.text, &joined.changes);
    let _ = rt::block_on(client.leave_doc(&doc_id));
    Ok((doc_id, joined.text, reports))
}

/// Compute the local buffer text after applying conflict `resolution` to `hunks`.
/// Returns `Some(next)` only when the local text actually changes, kept strictly
/// symmetric with [`build_promote_ops`].
pub fn compute_local_text_after_resolution(
    current: &str, hunks: &[LocalHunkInput], reports: &[HunkConflictReport],
    resolution: ConflictResolution,
) -> Option<String> {
    let mut replacements: Vec<(usize, usize, usize, usize, String)> = Vec::new();
    for report in reports {
        let Some(hunk) = hunks.get(report.index) else {
            continue;
        };
        let Ok(plan) = build_promote_ops(&report.status, hunk, resolution) else {
            continue;
        };
        if let Some(replacement) = plan.local_result_text {
            replacements.push((hunk.from, hunk.to, hunk.base_from, report.index, replacement));
        }
    }
    if replacements.is_empty() {
        return None;
    }
    replacements.sort_by_key(|(from, to, base_from, index, _)| {
        std::cmp::Reverse((*from, *to, *base_from, *index))
    });
    let mut next = current.to_string();
    for (from, to, _, _, replacement) in replacements {
        let start = from.min(next.len());
        let end = to.min(next.len()).max(start);
        if next.is_char_boundary(start) && next.is_char_boundary(end) {
            next.replace_range(start..end, &replacement);
        }
    }
    (next != current).then_some(next)
}

/// Reconstruct the pre-suggestion document text by inverting Overleaf's open
/// `TrackedChange`s in descending UTF-16 position order (preserving document
/// order for co-located deletions and refusing to split UTF-16 surrogate pairs).
pub fn overleaf_older_text_from_changes(current: &str, changes: &[TrackedChange]) -> String {
    if changes.is_empty() {
        return current.to_string();
    }
    let mut units: Vec<u16> = current.encode_utf16().collect();
    let mut ordered: Vec<(usize, &TrackedChange)> = changes.iter().enumerate().collect();
    ordered.sort_by(|(ia, a), (ib, b)| {
        b.position
            .cmp(&a.position)
            .then_with(|| a.deletion.cmp(&b.deletion))
            .then_with(|| ib.cmp(ia))
    });
    for (_, change) in ordered {
        let Ok(pos) = usize::try_from(change.position) else {
            continue;
        };
        if pos > units.len() {
            continue;
        }
        if change.deletion {
            if change.text.is_empty() {
                continue;
            }
            let at = pos;
            // Never splice in the middle of a UTF-16 surrogate pair.
            if at > 0 && at < units.len() && (0xDC00..=0xDFFF).contains(&units[at]) {
                continue;
            }
            units.splice(at..at, change.text.encode_utf16());
        } else {
            let text_u16: Vec<u16> = change.text.encode_utf16().collect();
            if text_u16.is_empty() {
                continue;
            }
            let Some(end) = pos.checked_add(text_u16.len()) else {
                continue;
            };
            if end <= units.len() && units[pos..end] == text_u16[..] {
                units.drain(pos..end);
            }
        }
    }
    String::from_utf16_lossy(&units)
}

pub(super) type PromoteBatches =
    (Vec<OtOp>, Vec<OtOp>, usize, usize, Vec<usize>, Vec<(usize, String)>);

pub(super) fn build_promote_batches(
    reports: &[HunkConflictReport], hunks: &[LocalHunkInput], chosen: ConflictResolution,
    can_write: bool,
) -> Result<PromoteBatches, String> {
    // Process from end of document backwards; tie-break descending by
    // `(base_from, from, index)` so co-located edits stay in forward document order
    // even if `hunks` was not pre-sorted.
    let mut ordered: Vec<&HunkConflictReport> = reports.iter().collect();
    ordered.sort_by_key(|report| {
        std::cmp::Reverse((
            report.status.remote_pos(),
            hunks[report.index].base_from,
            hunks[report.index].from,
            report.index,
        ))
    });

    let mut plans: Vec<(usize, usize, PromotePlan)> = Vec::with_capacity(ordered.len());
    let mut prev_pos: Option<usize> = None;
    for report in ordered {
        let pos = report.status.remote_pos();
        let hunk = &hunks[report.index];
        let plan = build_promote_ops(&report.status, hunk, chosen)?;
        // Reject overlapping mapped spans across distinct hunks before sending
        // anything, comparing strictly in Overleaf's remote coordinates.
        // `AcceptLocalOnly` sends zero remote OT ops, so skip remote overlap checks.
        if chosen != ConflictResolution::AcceptLocalOnly {
            let coord_ops = if !plan.revert_plain_ops.is_empty() {
                &plan.revert_plain_ops
            } else {
                &plan.tracked_ops
            };
            let op_end = coord_ops
                .iter()
                .map(|op| op.p + op.d.as_deref().map_or(0, utf16_len))
                .max()
                .unwrap_or(pos)
                .max(report.status.remote_span_end(pos));
            if let Some(later_start) = prev_pos {
                if op_end > later_start {
                    return Err(
                        "Two selected edits map to overlapping ranges on Overleaf. Resolve them one at a time."
                            .to_string(),
                    );
                }
            }
            prev_pos = Some(pos);
        }
        plans.push((report.index, pos, plan));
    }

    // Build atomic plain-revert batch (step 1) and validate locally.
    let mut revert_batch: Vec<OtOp> = Vec::new();
    let mut reverted_plain_count = 0usize;
    let mut revert_deltas: Vec<(usize, usize, isize)> = Vec::new();
    for &(idx, pos, ref plan) in &plans {
        if !plan.revert_plain_ops.is_empty() {
            if !can_write {
                return Err(
                    "Reviewer accounts cannot revert plain text on Overleaf to turn it into a suggestion."
                        .to_string(),
                );
            }
            if !lands_as_sent(&plan.revert_plain_ops) {
                return Err(
                    "This edit contains carriage returns or emoji/math symbols outside the BMP that Overleaf cannot promote live."
                        .to_string(),
                );
            }
            revert_batch.extend(plan.revert_plain_ops.clone());
            revert_deltas.push((pos, idx, ops_net_utf16_delta(&plan.revert_plain_ops)));
            reverted_plain_count += 1;
        }
    }

    // Build atomic tracked batch (step 2), shifting offsets by any strictly
    // earlier step-1 plain reverts using the exact same total order as `ordered`.
    let mut tracked_batch: Vec<OtOp> = Vec::new();
    let mut sent_count = 0usize;
    let mut accepted_indices = Vec::new();
    for &(idx, pos, ref plan) in &plans {
        if !plan.tracked_ops.is_empty() {
            if !lands_as_sent(&plan.tracked_ops) {
                return Err(
                    "This edit contains carriage returns or emoji/math symbols outside the BMP that Overleaf cannot promote live."
                        .to_string(),
                );
            }
            let shift: isize = revert_deltas
                .iter()
                .filter(|&&(rpos, ridx, _)| {
                    (rpos, hunks[ridx].base_from, hunks[ridx].from, ridx)
                        < (pos, hunks[idx].base_from, hunks[idx].from, idx)
                })
                .map(|&(_, _, delta)| delta)
                .sum();
            for op in &plan.tracked_ops {
                let shifted_p = op.p.checked_add_signed(shift).ok_or_else(|| {
                    "Computed negative offset while preparing suggestion.".to_string()
                })?;
                tracked_batch.push(OtOp {
                    p: shifted_p,
                    i: op.i.clone(),
                    d: op.d.clone(),
                    u: op.u,
                });
            }
            sent_count += 1;
        }
        if plan.accept_local_hunk {
            accepted_indices.push(idx);
        }
    }

    let mut accepted_base_replacements: Vec<(usize, String)> = plans
        .iter()
        .filter(|(_, _, plan)| plan.accept_local_hunk)
        .map(|(idx, _, plan)| {
            let hunk = &hunks[*idx];
            let rep = plan.local_result_text.clone().unwrap_or_else(|| hunk.added.clone());
            (*idx, rep)
        })
        .collect();
    accepted_base_replacements.sort_by_key(|(idx, _)| *idx);

    Ok((
        revert_batch,
        tracked_batch,
        reverted_plain_count,
        sent_count,
        accepted_indices,
        accepted_base_replacements,
    ))
}

/// Promote local hunks of a document to Overleaf suggestions atomically per batch.
///
/// If `resolution` is `None` and any hunk is not `CleanToSend`, returns
/// `PromoteOutcome::Conflicts` without mutating Overleaf.
pub fn promote_file_hunks(
    config_dir: &Path, root: &Path, path: &str, base: &str, current: &str,
    hunks: &[LocalHunkInput], resolution: Option<ConflictResolution>,
) -> Result<PromoteOutcome, String> {
    if hunks.is_empty() {
        return Ok(PromoteOutcome::Promoted {
            sent_count: 0,
            reverted_plain_count: 0,
            accepted_indices: Vec::new(),
            updated_local_text: None,
            accepted_base_replacements: Vec::new(),
        });
    }
    validate_hunks(base, current, hunks)?;
    if resolution == Some(ConflictResolution::AcceptLocalOnly) {
        return Ok(PromoteOutcome::Promoted {
            sent_count: 0,
            reverted_plain_count: 0,
            accepted_indices: (0..hunks.len()).collect(),
            updated_local_text: None,
            accepted_base_replacements: hunks
                .iter()
                .enumerate()
                .map(|(i, h)| (i, h.added.clone()))
                .collect(),
        });
    }
    let norm_path = normalize_doc_path(path);
    let remote = Remote::open(config_dir, root)?;
    if remote.state.paused {
        return Err(
            "Syncing is paused for this project. Resume it in Settings → Overleaf.".to_string()
        );
    }
    if remote.state.sync_via == crate::overleaf::link::SyncVia::Git {
        return Err("Overleaf Review sync isn’t available with Git bridge sync.".to_string());
    }
    let (client, events) = connect_channel(&remote)?;
    let client = ChannelGuard(client);
    let project = client.project();
    let effective_cap = if project.track_changes_capability != TrackChangesCapability::Unknown {
        project.track_changes_capability
    } else if project.track_changes {
        TrackChangesCapability::Supported
    } else {
        TrackChangesCapability::parse(remote.state.track_changes_capability.as_deref())
    };
    if effective_cap != TrackChangesCapability::Supported {
        return Err("Track Changes isn't available on this Overleaf project.".to_string());
    }
    if !project.permission.can_suggest() {
        return Err(
            "Your Overleaf account cannot directly promote edits in this project.".to_string()
        );
    }
    let doc_id = project
        .docs
        .iter()
        .find(|doc| doc.path == norm_path)
        .map(|doc| doc.id.clone())
        .ok_or_else(|| format!("\"{path}\" is not an editable Overleaf document."))?;

    let joined = rt::block_on(client.join_doc(&doc_id, None))?;
    let reports = analyze_hunks_against_remote(base, current, hunks, &joined.text, &joined.changes);
    let has_conflicts =
        reports.iter().any(|report| !matches!(report.status, HunkSyncStatus::CleanToSend { .. }));
    if has_conflicts && resolution.is_none() {
        let _ = rt::block_on(client.leave_doc(&doc_id));
        return Ok(PromoteOutcome::Conflicts { doc_id, remote_text: joined.text, reports });
    }

    let chosen = resolution.unwrap_or(ConflictResolution::KeepMineAsSuggestion);
    let (
        revert_batch,
        tracked_batch,
        reverted_plain_count,
        sent_count,
        mut accepted_indices,
        accepted_base_replacements,
    ) = build_promote_batches(&reports, hunks, chosen, project.permission.can_write())?;

    let mut version = joined.version;
    let mut current_remote = joined.text.clone();
    let mut reverted_in_step1 = false;
    // Pre-validate both Step 1 and Step 2 locally before mutating Overleaf so
    // Step 2's applicability check can never fail after Step 1 already landed.
    let planned_after_revert = if !revert_batch.is_empty() {
        Some(ot::apply_ops(&current_remote, &revert_batch).ok_or_else(|| {
            "Overleaf text changed unexpectedly before reverting plain text.".to_string()
        })?)
    } else {
        None
    };
    if !tracked_batch.is_empty() {
        let step2_base = planned_after_revert.as_deref().unwrap_or(current_remote.as_str());
        if ot::apply_ops(step2_base, &tracked_batch).is_none() {
            return Err(
                "Overleaf text changed unexpectedly while preparing suggestions.".to_string()
            );
        }
    }
    if !revert_batch.is_empty() {
        loop {
            match events.try_recv() {
                Ok(RealtimeEvent::DocUpdate { doc_id: ref id, .. }) if id == &doc_id => {
                    return Err(
                        "Overleaf changed while preparing suggestions; please retry.".to_string()
                    );
                }
                Ok(RealtimeEvent::Disconnected { reason }) => return Err(reason),
                Ok(RealtimeEvent::OtError { doc_id: ref id, message })
                    if id == &doc_id || id.is_empty() =>
                {
                    return Err(message);
                }
                Ok(_) => {}
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    return Err(
                        "Overleaf live connection closed before sending suggestions.".to_string()
                    );
                }
            }
        }
        let after_revert = planned_after_revert.expect("pre-validated above");
        let hash = lands_as_sent(&revert_batch).then(|| doc_hash(&after_revert));
        rt::block_on(client.send_ops(
            &doc_id,
            version,
            revert_batch,
            false,
            Submission { hash: hash.as_deref(), ..Submission::default() },
        ))?;
        let (ack_version, saw_concurrent) = await_applied(&events, &doc_id)?;
        if saw_concurrent || ack_version != version {
            return Err(
                "Overleaf changed while reverting plain text; check the document before retrying."
                    .to_string(),
            );
        }
        version = ack_version + 1;
        current_remote = after_revert;
        reverted_in_step1 = true;
    }

    if !tracked_batch.is_empty() {
        let Some(after_tracked) = ot::apply_ops(&current_remote, &tracked_batch) else {
            return Err(
                "Overleaf text changed unexpectedly while preparing suggestions.".to_string()
            );
        };
        let hash = lands_as_sent(&tracked_batch).then(|| doc_hash(&after_tracked));
        let send_res = rt::block_on(client.send_ops(
            &doc_id,
            version,
            tracked_batch,
            true,
            Submission { hash: hash.as_deref(), ..Submission::default() },
        ));
        let ack_res = send_res
            .map_err(AwaitAppliedError::Ambiguous)
            .and_then(|_| await_applied_outcome(&events, &doc_id));
        // On `Ok((_ack_version, _saw_concurrent))`, the server already
        // transformed and committed this final tracked batch; returning `Err`
        // on concurrent updates would tempt callers to retry and duplicate
        // suggestions on Overleaf.
        if let Err(err) = ack_res {
            if reverted_in_step1 {
                let err_msg = match &err {
                    AwaitAppliedError::Rejected(msg) | AwaitAppliedError::Ambiguous(msg) => msg,
                };
                // Only roll back automatically on an explicit server rejection.
                // On timeouts or disconnects, Step 2 may still apply server-side.
                if !matches!(err, AwaitAppliedError::Rejected(_)) {
                    return Err(format!(
                        "Could not confirm suggestions after reverting plain text ({err_msg}); Overleaf may still apply them. Check Overleaf before retrying."
                    ));
                }
                // Re-join and require BOTH exact version and text match (tracked
                // deletions occupy no characters in `fresh.text`).
                let restored = match rt::block_on(client.join_doc(&doc_id, None)) {
                    Ok(fresh) if fresh.version == version && fresh.text == current_remote => {
                        let restore_ops = ot::precise_ops(&fresh.text, &joined.text);
                        if restore_ops.is_empty() {
                            true
                        } else if lands_as_sent(&restore_ops) {
                            // Inspect queued events instead of discarding them blindly.
                            let mut unsafe_event = false;
                            loop {
                                match events.try_recv() {
                                    Ok(RealtimeEvent::Disconnected { .. })
                                    | Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                                        unsafe_event = true;
                                        break;
                                    }
                                    Ok(RealtimeEvent::OtError { doc_id: ref id, .. })
                                        if id == &doc_id || id.is_empty() =>
                                    {
                                        unsafe_event = true;
                                        break;
                                    }
                                    Ok(RealtimeEvent::DocAck { doc_id: ref id, .. })
                                    | Ok(RealtimeEvent::DocUpdate { doc_id: ref id, .. })
                                        if id == &doc_id =>
                                    {
                                        unsafe_event = true;
                                        break;
                                    }
                                    Ok(_) => {}
                                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                                }
                            }
                            if unsafe_event {
                                false
                            } else {
                                let restore_hash = doc_hash(&joined.text);
                                let acked = rt::block_on(client.send_ops(
                                    &doc_id,
                                    fresh.version,
                                    restore_ops,
                                    false,
                                    Submission {
                                        hash: Some(&restore_hash),
                                        ..Submission::default()
                                    },
                                ))
                                .and_then(|_| await_applied(&events, &doc_id))
                                .is_ok_and(|(ack_v, saw_c)| !saw_c && ack_v == fresh.version);
                                acked
                                    && rt::block_on(client.join_doc(&doc_id, None)).is_ok_and(
                                        |confirmed| {
                                            confirmed.text == joined.text
                                                && confirmed.version == fresh.version + 1
                                        },
                                    )
                            }
                        } else {
                            false
                        }
                    }
                    _ => false,
                };
                if restored {
                    return Err(format!(
                        "Failed to apply suggestions ({err_msg}). Reverted plain text was restored on Overleaf; please retry."
                    ));
                }
                return Err(format!(
                    "Failed to confirm suggestions after reverting plain text ({err_msg}); Overleaf's document changed or could not be restored automatically. Check Overleaf before retrying."
                ));
            }
            return Err(match err {
                AwaitAppliedError::Rejected(msg) | AwaitAppliedError::Ambiguous(msg) => msg,
            });
        }
    }

    accepted_indices.sort();
    let updated_local_text = compute_local_text_after_resolution(current, hunks, &reports, chosen);
    let _ = rt::block_on(client.leave_doc(&doc_id));
    Ok(PromoteOutcome::Promoted {
        sent_count,
        reverted_plain_count,
        accepted_indices,
        updated_local_text,
        accepted_base_replacements,
    })
}
