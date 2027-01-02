use super::*;

struct MappedSpan {
    start: usize,
    end: usize,
    touched: bool,
    /// When a pure-insertion point sits right after a remote delete+insert
    /// replacement, records the UTF-16 start of that replacement so callers can
    /// catch duplicate-insertion or co-author-overlap conflicts on the left.
    left_replace_start: Option<usize>,
    /// When a pure-insertion point sits right before a remote delete+insert
    /// replacement, records the UTF-16 end of that replacement so callers can
    /// catch duplicate-insertion conflicts (e.g. `"a b"` -> `"a Xb"` vs `"a X"`).
    right_replace_end: Option<usize>,
}

/// Map a UTF-16 span `[base_start, base_end)` from `local_base` forward through
/// `ops` (which transform `local_base` into `remote_text`).
fn map_base_span_through_ops(base_start: usize, base_end: usize, ops: &[OtOp]) -> MappedSpan {
    let is_point = base_start == base_end;
    let mut start = base_start as isize;
    let mut end = base_end as isize;
    let mut touched = false;
    let mut replaced_at: Option<isize> = None;
    let mut last_deleted_left_at: Option<isize> = None;
    let mut last_deleted_right_at: Option<isize> = None;
    let mut left_replace_start: Option<isize> = None;
    let mut right_replace_end: Option<isize> = None;
    for op in ops {
        let p = op.p as isize;
        if let Some(removed) = &op.d {
            let len = utf16_len(removed) as isize;
            if len > 0 {
                if is_point {
                    if p + len <= start {
                        last_deleted_left_at = (p + len == start).then_some(p);
                        left_replace_start = if p + len == start {
                            None
                        } else {
                            left_replace_start.map(|l| {
                                if p + len <= l {
                                    l - len
                                } else if p < l {
                                    p
                                } else {
                                    l
                                }
                            })
                        };
                        start -= len;
                        end -= len;
                        replaced_at = None;
                        last_deleted_right_at = None;
                        right_replace_end = right_replace_end.map(|r| r - len);
                    } else if p < start {
                        // Deletion strictly straddles our insertion point.
                        start = p;
                        end = p;
                        touched = true;
                        replaced_at = Some(p);
                        last_deleted_left_at = None;
                        last_deleted_right_at = None;
                        left_replace_start = None;
                        right_replace_end = None;
                    } else if p == start {
                        // Remote deleted text strictly to the right of our point.
                        last_deleted_left_at = None;
                        last_deleted_right_at = Some(p);
                        replaced_at = None;
                        right_replace_end = None;
                    } else {
                        last_deleted_left_at = None;
                        last_deleted_right_at = None;
                        if right_replace_end.is_some_and(|r| p < r) {
                            right_replace_end =
                                right_replace_end.map(|r| if p + len >= r { p } else { r - len });
                        }
                    }
                } else if p + len <= start {
                    start -= len;
                    end -= len;
                    replaced_at = None;
                } else if p < end {
                    touched = true;
                    replaced_at = (p <= start).then_some(p);
                    let new_start = start.min(p);
                    let new_end = if p + len >= end { p } else { end - len };
                    start = new_start;
                    end = new_end.max(new_start);
                }
            }
        }
        if let Some(inserted) = &op.i {
            let len = utf16_len(inserted) as isize;
            if len > 0 {
                if is_point {
                    if p < start {
                        left_replace_start =
                            left_replace_start.map(|l| if p <= l { l + len } else { l });
                        start += len;
                        end += len;
                        replaced_at = None;
                        last_deleted_left_at = None;
                        last_deleted_right_at = None;
                        right_replace_end = right_replace_end.map(|r| r + len);
                    } else if p == start {
                        if last_deleted_left_at == Some(p) && replaced_at != Some(p) {
                            // Remote replaced text ending right before our point;
                            // shift our insertion point past that replacement without
                            // swallowing it into `remote_slice`, while recording its
                            // start for left-side duplicate/overlap checks.
                            left_replace_start = Some(p);
                            start += len;
                            end += len;
                            right_replace_end = right_replace_end.map(|r| r + len);
                            last_deleted_left_at = None;
                        } else if last_deleted_right_at == Some(p) && replaced_at != Some(p) {
                            // Remote replaced text starting right after our point;
                            // keep our insertion point cleanly before that word,
                            // while remembering the replacement span for duplicate checks.
                            last_deleted_left_at = None;
                            last_deleted_right_at = None;
                            right_replace_end = Some(p + len);
                        } else {
                            end += len;
                            touched = true;
                            replaced_at = None;
                            last_deleted_left_at = None;
                            last_deleted_right_at = None;
                            left_replace_start = None;
                            right_replace_end = None;
                        }
                    } else {
                        last_deleted_left_at = None;
                        last_deleted_right_at = None;
                        if right_replace_end.is_some_and(|r| p < r) {
                            right_replace_end = right_replace_end.map(|r| r + len);
                        }
                    }
                } else if p <= start {
                    if replaced_at == Some(p) {
                        // Paired delete+insert replacement overlapped our start;
                        // capture the replacement text into `remote_slice`.
                        end += len;
                        replaced_at = None;
                    } else {
                        // Pure insertion before a non-empty span shifts it right
                        // without swallowing the remote insertion into `remote_slice`.
                        start += len;
                        end += len;
                    }
                } else if p < end {
                    end += len;
                    touched = true;
                }
            }
        }
    }
    let s = start.max(0) as usize;
    let e = end.max(start).max(0) as usize;
    let left_start =
        left_replace_start.map(|l| l.clamp(0, start.max(0)) as usize).filter(|&l| l < s);
    let right_end = right_replace_end.map(|r| r.max(start).max(0) as usize).filter(|&r| r > s);
    MappedSpan {
        start: s,
        end: e,
        touched,
        left_replace_start: left_start,
        right_replace_end: right_end,
    }
}

pub(super) fn suggestions_overlap_span(
    remote_changes: &[TrackedChange], start: usize, end: usize,
) -> Vec<TrackedChange> {
    let hunk_is_point = start == end;
    remote_changes
        .iter()
        .filter(|change| {
            let Ok(c_start) = usize::try_from(change.position) else {
                return false;
            };
            let c_end = if change.deletion {
                c_start
            } else {
                c_start.saturating_add(utf16_len(&change.text))
            };
            let change_is_point = c_start == c_end;
            match (hunk_is_point, change_is_point) {
                (true, true) => c_start == start,
                (true, false) => c_start <= start && start <= c_end,
                (false, true) => start <= c_start && c_start <= end,
                (false, false) => c_start < end && start < c_end,
            }
        })
        .cloned()
        .collect()
}

/// Classify each local hunk against Overleaf's current text and open suggestions.
pub fn analyze_hunks_against_remote(
    local_base: &str, local_current: &str, hunks: &[LocalHunkInput], remote_text: &str,
    remote_changes: &[TrackedChange],
) -> Vec<HunkConflictReport> {
    let remote_units: Vec<u16> = remote_text.encode_utf16().collect();
    let ops_base_to_remote = if remote_text == local_base {
        Vec::new()
    } else {
        ot::precise_ops(local_base, remote_text)
    };
    let same_as_base = remote_text == local_base;
    let same_as_current = remote_text == local_current;

    hunks
        .iter()
        .enumerate()
        .map(|(index, hunk)| {
            let base_start =
                local_base.get(..hunk.base_from.min(local_base.len())).map_or(0, utf16_len);
            let base_end = local_base
                .get(..hunk.base_to.min(local_base.len()))
                .map_or(base_start, utf16_len)
                .max(base_start);

            let mapped = if same_as_base {
                MappedSpan {
                    start: base_start,
                    end: base_end,
                    touched: false,
                    left_replace_start: None,
                    right_replace_end: None,
                }
            } else if same_as_current {
                let start =
                    local_current.get(..hunk.from.min(local_current.len())).map_or(0, utf16_len);
                let end = start.saturating_add(utf16_len(&hunk.added));
                MappedSpan {
                    start,
                    end,
                    touched: true,
                    left_replace_start: None,
                    right_replace_end: None,
                }
            } else {
                map_base_span_through_ops(base_start, base_end, &ops_base_to_remote)
            };
            let remote_pos_utf16 = mapped.start.min(remote_units.len());
            let mapped_end_utf16 = mapped.end.min(remote_units.len()).max(remote_pos_utf16);
            let touched = mapped.touched;
            let remote_slice = utf16_slice(&remote_units, remote_pos_utf16, mapped_end_utf16);

            // Check adjacent remote replacements (left and right) BEFORE
            // point-overlap matching so a co-author replacement suggestion
            // ending or starting at `remote_pos_utf16` still sets
            // `adjacent_remote_replace: true`.
            if !same_as_base
                && !same_as_current
                && !touched
                && hunk.removed.is_empty()
                && !hunk.added.is_empty()
            {
                let adj_start =
                    mapped.left_replace_start.map_or(remote_pos_utf16, |l| l.min(remote_pos_utf16));
                let adj_end = mapped
                    .right_replace_end
                    .map_or(remote_pos_utf16, |r| r.min(remote_units.len()).max(remote_pos_utf16));
                if adj_start < adj_end {
                    let adj_overlaps = suggestions_overlap_span(remote_changes, adj_start, adj_end);
                    if !adj_overlaps.is_empty() {
                        return HunkConflictReport {
                            index,
                            status: HunkSyncStatus::OverlapsCoauthorSuggestion {
                                remote_pos_utf16,
                                remote_slice: utf16_slice(&remote_units, adj_start, adj_end),
                                suggestions: adj_overlaps,
                                adjacent_remote_replace: true,
                            },
                        };
                    }
                    let added_trim = hunk.added.trim();
                    let overlaps_replaced = |replaced_with: &str| {
                        let replaced_trim = replaced_with.trim();
                        !replaced_with.is_empty()
                            && (replaced_with.contains(&hunk.added)
                                || hunk.added.contains(replaced_with)
                                || (!added_trim.is_empty()
                                    && !replaced_trim.is_empty()
                                    && (replaced_trim.contains(added_trim)
                                        || added_trim.contains(replaced_trim))))
                    };
                    let mut matched_slice: Option<String> = None;
                    if adj_start < remote_pos_utf16 {
                        let left_slice = utf16_slice(&remote_units, adj_start, remote_pos_utf16);
                        if overlaps_replaced(&left_slice) {
                            matched_slice = Some(left_slice);
                        }
                    }
                    if matched_slice.is_none() && remote_pos_utf16 < adj_end {
                        let right_slice = utf16_slice(&remote_units, remote_pos_utf16, adj_end);
                        if overlaps_replaced(&right_slice) {
                            matched_slice = Some(right_slice);
                        }
                    }
                    if matched_slice.is_none()
                        && adj_start < remote_pos_utf16
                        && remote_pos_utf16 < adj_end
                    {
                        let full_slice = utf16_slice(&remote_units, adj_start, adj_end);
                        if overlaps_replaced(&full_slice) {
                            matched_slice = Some(full_slice);
                        }
                    }
                    if let Some(replaced_with) = matched_slice {
                        return HunkConflictReport {
                            index,
                            status: HunkSyncStatus::DivergedFromRemote {
                                remote_pos_utf16,
                                remote_slice: replaced_with,
                                adjacent_remote_replace: true,
                            },
                        };
                    }
                }
            }

            let overlapping =
                suggestions_overlap_span(remote_changes, remote_pos_utf16, mapped_end_utf16);
            if !overlapping.is_empty() {
                return HunkConflictReport {
                    index,
                    status: HunkSyncStatus::OverlapsCoauthorSuggestion {
                        remote_pos_utf16,
                        remote_slice,
                        suggestions: overlapping,
                        adjacent_remote_replace: false,
                    },
                };
            }

            let status = if same_as_base {
                if remote_slice == hunk.removed {
                    HunkSyncStatus::CleanToSend { remote_pos_utf16 }
                } else {
                    HunkSyncStatus::DivergedFromRemote {
                        remote_pos_utf16,
                        remote_slice,
                        adjacent_remote_replace: false,
                    }
                }
            } else if same_as_current {
                HunkSyncStatus::AlreadySyncedPlain { remote_pos_utf16 }
            } else if !touched {
                if let Some(run_status) = classify_repeated_token_hunk(
                    local_base,
                    hunks,
                    hunk,
                    &ops_base_to_remote,
                    remote_text,
                    &remote_units,
                    remote_changes,
                ) {
                    return HunkConflictReport { index, status: run_status };
                }
                if remote_slice == hunk.removed {
                    HunkSyncStatus::CleanToSend { remote_pos_utf16 }
                } else {
                    HunkSyncStatus::DivergedFromRemote {
                        remote_pos_utf16,
                        remote_slice,
                        adjacent_remote_replace: false,
                    }
                }
            } else if remote_slice == hunk.added {
                HunkSyncStatus::AlreadySyncedPlain { remote_pos_utf16 }
            } else {
                HunkSyncStatus::DivergedFromRemote {
                    remote_pos_utf16,
                    remote_slice,
                    adjacent_remote_replace: false,
                }
            };

            HunkConflictReport { index, status }
        })
        .collect()
}

fn expand_token_run(text: &str, mut from: usize, mut to: usize, token: &str) -> (usize, usize) {
    if token.is_empty() || from > to || to > text.len() {
        return (from, to);
    }
    while from >= token.len() && text.get(from - token.len()..from) == Some(token) {
        from -= token.len();
    }
    while text.get(to..to + token.len()) == Some(token) {
        to += token.len();
    }
    (from, to)
}

fn expand_utf16_token_run(
    units: &[u16], mut start: usize, mut end: usize, token_units: &[u16],
) -> (usize, usize) {
    if token_units.is_empty() || start > end || end > units.len() {
        return (start, end);
    }
    while start >= token_units.len() && &units[start - token_units.len()..start] == token_units {
        start -= token_units.len();
    }
    while units.len() - end >= token_units.len()
        && &units[end..end + token_units.len()] == token_units
    {
        end += token_units.len();
    }
    (start, end)
}

/// Expand a base UTF-16 span `[run_start, run_end)` outward when a delete op
/// in `ops` (in sequential post-previous-op coordinates) straddles its edge.
fn expand_span_over_straddling_deletes(
    run_start: usize, run_end: usize, base_len: usize, ops: &[OtOp],
) -> (usize, usize) {
    let mut start = run_start as isize;
    let mut end = run_end as isize;
    let mut extra_left = 0usize;
    let mut extra_right = 0usize;
    let mut replaced_at: Option<isize> = None;

    for op in ops {
        let p = op.p as isize;
        if let Some(removed) = &op.d {
            let len = utf16_len(removed) as isize;
            if len > 0 {
                if p + len <= start {
                    start -= len;
                    end -= len;
                    replaced_at = None;
                } else if p < end {
                    if p < start {
                        extra_left = extra_left.saturating_add((start - p) as usize);
                    }
                    if p + len > end {
                        extra_right = extra_right.saturating_add((p + len - end) as usize);
                    }
                    replaced_at = (p <= start).then_some(p);
                    let new_start = start.min(p);
                    let new_end = if p + len >= end { p } else { end - len };
                    start = new_start;
                    end = new_end.max(new_start);
                }
            }
        }
        if let Some(inserted) = &op.i {
            let len = utf16_len(inserted) as isize;
            if len > 0 {
                if p <= start {
                    if replaced_at == Some(p) {
                        end += len;
                        replaced_at = None;
                    } else {
                        start += len;
                        end += len;
                    }
                } else if p < end {
                    end += len;
                }
            }
        }
    }
    let ext_start = run_start.saturating_sub(extra_left);
    let ext_end = run_end.saturating_add(extra_right).min(base_len);
    (ext_start, ext_end.max(ext_start))
}

/// Disambiguate deletions and pure insertions inside contiguous repeated-token
/// runs (e.g. `"the the end"` -> `"the end"` vs remote `"the end!"`, or
/// `"a\n\nb"` -> `"a\n\n\nb"` vs remote `"a\n\n\nb!"`), where a minimal diff
/// against remote can align away the untouched copy at the hunk's exact offset.
pub(super) fn classify_repeated_token_hunk(
    local_base: &str, all_hunks: &[LocalHunkInput], hunk: &LocalHunkInput,
    ops_base_to_remote: &[OtOp], remote_text: &str, remote_units: &[u16],
    remote_changes: &[TrackedChange],
) -> Option<HunkSyncStatus> {
    let _ = remote_text;
    if hunk.added.is_empty() && !hunk.removed.is_empty() {
        let base_from = hunk.base_from.min(local_base.len());
        let base_to = hunk.base_to.min(local_base.len()).max(base_from);
        if local_base.get(base_from..base_to) != Some(hunk.removed.as_str()) {
            return None;
        }
        let (run_from, run_to) = expand_token_run(local_base, base_from, base_to, &hunk.removed);
        if run_to - run_from <= hunk.removed.len() {
            return None;
        }
        let run_start = local_base.get(..run_from).map_or(0, utf16_len);
        let run_end = local_base.get(..run_to).map_or(run_start, utf16_len).max(run_start);
        // When `precise_ops` aligns a character across the token boundary (e.g.
        // `"the the end"` -> `"the end!"` becomes `delete(4, "th")`,
        // `delete(5, " e")`, `insert(7, "!")`), expand the checked base span
        // across any delete that straddles either edge of the run.
        let base_units: Vec<u16> = local_base.encode_utf16().collect();
        let (ext_start, ext_end) = expand_span_over_straddling_deletes(
            run_start,
            run_end,
            base_units.len(),
            ops_base_to_remote,
        );
        let MappedSpan { start: r_start, end: r_end, touched: run_touched, .. } =
            map_base_span_through_ops(ext_start, ext_end, ops_base_to_remote);
        if !run_touched {
            return None;
        }
        let r_start = r_start.min(remote_units.len());
        let r_end = r_end.min(remote_units.len()).max(r_start);
        let removed_u16_len = utf16_len(&hunk.removed);
        if run_start.saturating_add(removed_u16_len) > ext_end {
            return None;
        }
        let mut expected_units =
            Vec::with_capacity((ext_end - ext_start).saturating_sub(removed_u16_len));
        expected_units.extend_from_slice(&base_units[ext_start..run_start]);
        expected_units.extend_from_slice(&base_units[run_start + removed_u16_len..ext_end]);
        if &remote_units[r_start..r_end] == expected_units.as_slice() {
            let overlapping = suggestions_overlap_span(remote_changes, r_start, r_end);
            if !overlapping.is_empty() {
                return Some(HunkSyncStatus::OverlapsCoauthorSuggestion {
                    remote_pos_utf16: r_start,
                    remote_slice: utf16_slice(remote_units, r_start, r_end),
                    suggestions: overlapping,
                    adjacent_remote_replace: false,
                });
            }
            let interfered = all_hunks.iter().any(|other| {
                if std::ptr::eq(other, hunk) {
                    return false;
                }
                if other.base_from <= run_to && other.base_to >= run_from {
                    return true;
                }
                let other_u16_from =
                    local_base.get(..other.base_from.min(local_base.len())).map_or(0, utf16_len);
                let other_u16_to = local_base
                    .get(..other.base_to.min(local_base.len()))
                    .map_or(other_u16_from, utf16_len)
                    .max(other_u16_from);
                other_u16_from <= ext_end && other_u16_to >= ext_start
            });
            if interfered {
                return Some(HunkSyncStatus::DivergedFromRemote {
                    remote_pos_utf16: r_start,
                    remote_slice: utf16_slice(remote_units, r_start, r_end),
                    adjacent_remote_replace: true,
                });
            }
            return Some(HunkSyncStatus::AlreadySyncedPlain {
                remote_pos_utf16: r_start.saturating_add(run_start - ext_start).min(r_end),
            });
        }
        return None;
    }

    if hunk.removed.is_empty() && !hunk.added.is_empty() {
        let base_pos = hunk.base_from.min(local_base.len());
        let (run_from, run_to) = expand_token_run(local_base, base_pos, base_pos, &hunk.added);
        if run_to <= run_from {
            return None;
        }
        let base_copies = (run_to - run_from) / hunk.added.len();
        let run_start = local_base.get(..run_from).map_or(0, utf16_len);
        let run_end = local_base.get(..run_to).map_or(run_start, utf16_len).max(run_start);
        let MappedSpan { start: r_start, end: r_end, .. } =
            map_base_span_through_ops(run_start, run_end, ops_base_to_remote);
        let token_units: Vec<u16> = hunk.added.encode_utf16().collect();
        let (rr_start, rr_end) = expand_utf16_token_run(
            remote_units,
            r_start.min(remote_units.len()),
            r_end.min(remote_units.len()).max(r_start.min(remote_units.len())),
            &token_units,
        );
        let remote_slice_run = utf16_slice(remote_units, rr_start, rr_end);
        let expected = hunk.added.repeat(base_copies + 1);
        if remote_slice_run.len() == expected.len() && remote_slice_run == expected {
            let overlapping = suggestions_overlap_span(remote_changes, rr_start, rr_end);
            if !overlapping.is_empty() {
                return Some(HunkSyncStatus::OverlapsCoauthorSuggestion {
                    remote_pos_utf16: rr_start,
                    remote_slice: remote_slice_run,
                    suggestions: overlapping,
                    adjacent_remote_replace: false,
                });
            }
            let interfered = all_hunks.iter().any(|other| {
                if std::ptr::eq(other, hunk) {
                    return false;
                }
                if !(other.base_from <= run_to && other.base_to >= run_from) {
                    return false;
                }
                let safe_left_insert = rr_start == r_start
                    && other.base_from == run_from
                    && other.base_to == run_from
                    && other.removed.is_empty()
                    && !other.added.contains(&hunk.added)
                    && !hunk.added.contains(&other.added)
                    && other.from < hunk.from;
                !safe_left_insert
            });
            if interfered {
                return Some(HunkSyncStatus::DivergedFromRemote {
                    remote_pos_utf16: rr_start,
                    remote_slice: remote_slice_run,
                    adjacent_remote_replace: true,
                });
            }
            return Some(HunkSyncStatus::AlreadySyncedPlain { remote_pos_utf16: rr_start });
        }
    }
    None
}
