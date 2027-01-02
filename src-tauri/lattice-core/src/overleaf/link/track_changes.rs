use super::*;

pub fn set_sync_track_changes(root: &Path, enabled: bool) -> Result<(), String> {
    set_sync_track_changes_with_unpromoted(root, enabled, None)
}

/// Enable or disable per-project Overleaf Review sync, atomically updating
/// persisted `unpromoted_track_changes_paths` (always cleared when disabling).
pub fn set_sync_track_changes_with_unpromoted(
    root: &Path, enabled: bool, unpromoted_paths: Option<Vec<String>>,
) -> Result<(), String> {
    with_state_lock(root, || {
        let mut state = load_state(root)?;
        if enabled && state.sync_via == SyncVia::Git {
            return Err(
                "Overleaf Review sync is unavailable while syncing through git.".to_string()
            );
        }
        let mut changed = state.sync_track_changes != enabled;
        state.sync_track_changes = enabled;
        if !enabled {
            if !state.unpromoted_track_changes_paths.is_empty() {
                state.unpromoted_track_changes_paths.clear();
                changed = true;
            }
            if !state.accepted_unpromoted_paths.is_empty() {
                state.accepted_unpromoted_paths.clear();
                changed = true;
            }
        } else if let Some(paths) = unpromoted_paths {
            let mut merged: std::collections::BTreeSet<String> =
                state.unpromoted_track_changes_paths.iter().cloned().collect();
            merged.extend(paths);
            let next: Vec<String> = merged.into_iter().collect();
            if state.unpromoted_track_changes_paths != next {
                state.unpromoted_track_changes_paths = next;
                changed = true;
            }
        }
        if !changed {
            return Ok(());
        }
        save_state(root, &state)
    })
}

/// Persist the current set of unpromoted local tracked-change paths, skipping
/// if the folder was relinked to a different Overleaf project meanwhile or if
/// Overleaf Review sync is turned off.
pub fn set_unpromoted_track_changes_paths(
    root: &Path, expected_project_id: &str, paths: Vec<String>,
) -> Result<(), String> {
    with_state_lock(root, || {
        let mut state = load_state(root)?;
        if state.project_id != expected_project_id || !state.sync_track_changes {
            return Ok(());
        }
        let next_set: std::collections::BTreeSet<String> = paths.into_iter().collect();
        let next: Vec<String> = next_set.iter().cloned().collect();
        let next_accepted: Vec<String> = state
            .accepted_unpromoted_paths
            .iter()
            .filter(|p| next_set.contains(*p))
            .cloned()
            .collect();
        if state.unpromoted_track_changes_paths == next
            && state.accepted_unpromoted_paths == next_accepted
        {
            return Ok(());
        }
        state.unpromoted_track_changes_paths = next;
        state.accepted_unpromoted_paths = next_accepted;
        save_state(root, &state)
    })
}

/// Atomically persist both `unpromoted_track_changes_paths` and
/// `accepted_unpromoted_paths` (always intersecting `accepted` with
/// `unpromoted`), skipping if relinked or if Overleaf Review sync is off.
pub fn set_unpromoted_and_accepted_paths(
    root: &Path, expected_project_id: &str, unpromoted_paths: Vec<String>,
    accepted_paths: Vec<String>,
) -> Result<(), String> {
    with_state_lock(root, || {
        let mut state = load_state(root)?;
        if state.project_id != expected_project_id || !state.sync_track_changes {
            return Ok(());
        }
        let next_unp_set: std::collections::BTreeSet<String> =
            unpromoted_paths.into_iter().collect();
        let next_unp: Vec<String> = next_unp_set.iter().cloned().collect();
        let next_acc: Vec<String> = accepted_paths
            .into_iter()
            .filter(|p| next_unp_set.contains(p))
            .collect::<std::collections::BTreeSet<String>>()
            .into_iter()
            .collect();
        if state.unpromoted_track_changes_paths == next_unp
            && state.accepted_unpromoted_paths == next_acc
        {
            return Ok(());
        }
        state.unpromoted_track_changes_paths = next_unp;
        state.accepted_unpromoted_paths = next_acc;
        save_state(root, &state)
    })
}

/// Like [`set_sync_track_changes_with_unpromoted`], but skips writing if the
/// folder was relinked to a different Overleaf project while the write was queued.
pub fn set_sync_track_changes_with_unpromoted_for_project(
    root: &Path, expected_project_id: &str, enabled: bool, unpromoted_paths: Option<Vec<String>>,
) -> Result<(), String> {
    with_state_lock(root, || {
        let mut state = load_state(root)?;
        if state.project_id != expected_project_id {
            return Ok(());
        }
        if enabled && state.sync_via == SyncVia::Git {
            return Err(
                "Overleaf Review sync is unavailable while syncing through git.".to_string()
            );
        }
        let mut changed = state.sync_track_changes != enabled;
        state.sync_track_changes = enabled;
        if !enabled {
            if !state.unpromoted_track_changes_paths.is_empty() {
                state.unpromoted_track_changes_paths.clear();
                changed = true;
            }
            if !state.accepted_unpromoted_paths.is_empty() {
                state.accepted_unpromoted_paths.clear();
                changed = true;
            }
        } else if let Some(paths) = unpromoted_paths {
            let mut merged: std::collections::BTreeSet<String> =
                state.unpromoted_track_changes_paths.iter().cloned().collect();
            merged.extend(paths);
            let next: Vec<String> = merged.into_iter().collect();
            if state.unpromoted_track_changes_paths != next {
                state.unpromoted_track_changes_paths = next;
                changed = true;
            }
        }
        if !changed {
            return Ok(());
        }
        save_state(root, &state)
    })
}

/// Like [`set_sync_track_changes`], but skips writing if the folder was
/// relinked to a different Overleaf project while the write was queued.
pub fn set_sync_track_changes_for_project(
    root: &Path, expected_project_id: &str, enabled: bool,
) -> Result<(), String> {
    set_sync_track_changes_with_unpromoted_for_project(root, expected_project_id, enabled, None)
}

/// Enable or disable automatically moving Agent edits to Overleaf suggestions
/// when Overleaf Review sync is active.
pub fn set_auto_move_agent_edits(root: &Path, enabled: bool) -> Result<(), String> {
    with_state_lock(root, || {
        let mut state = load_state(root)?;
        if state.auto_move_agent_edits == enabled {
            return Ok(());
        }
        state.auto_move_agent_edits = enabled;
        save_state(root, &state)
    })
}

/// Like [`set_auto_move_agent_edits`], but skips writing if the folder was
/// relinked to a different Overleaf project while the write was queued.
pub fn set_auto_move_agent_edits_for_project(
    root: &Path, expected_project_id: &str, enabled: bool,
) -> Result<(), String> {
    with_state_lock(root, || {
        let mut state = load_state(root)?;
        if state.project_id != expected_project_id || state.auto_move_agent_edits == enabled {
            return Ok(());
        }
        state.auto_move_agent_edits = enabled;
        save_state(root, &state)
    })
}

/// Persist the latest Overleaf Track Changes capability check result, skipping
/// if the folder was relinked to a different Overleaf project while the probe
/// was in flight. Never persists or stamps `Unknown` so probes retry cleanly.
pub fn record_track_changes_capability_for_project(
    root: &Path, expected_project_id: &str, capability: crate::overleaf_rt::TrackChangesCapability,
) -> Result<(), String> {
    use crate::overleaf_rt::TrackChangesCapability;
    if capability == TrackChangesCapability::Unknown {
        return Ok(());
    }
    with_state_lock(root, || {
        let mut state = load_state(root)?;
        if state.project_id != expected_project_id {
            return Ok(());
        }
        state.track_changes_capability = Some(capability.as_str().to_string());
        state.track_changes_checked_at = Some(now_iso());
        save_state(root, &state)
    })
}
