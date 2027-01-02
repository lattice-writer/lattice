use super::overleaf::{leased_rest_call, overleaf_config_dir, rest_call, settled, TASK};
use super::{run_blocking, scoped_root};
use crate::app_state::{AppState, Lease};
use lattice_core::overleaf;
use std::path::PathBuf;
use tauri::{AppHandle, State, Window};

pub(super) struct ReopenLocalRequest {
    pub config: PathBuf,
    pub project_id: String,
    pub name: String,
    pub parent: PathBuf,
    pub access_level: Option<String>,
    pub existing: PathBuf,
}

pub(super) async fn reopen_local_under_lease(
    app: &AppHandle, state: &AppState, request: ReopenLocalRequest,
) -> Result<PathBuf, String> {
    let ReopenLocalRequest { config, project_id, name, parent, access_level, existing } = request;
    let canon = std::fs::canonicalize(&existing).unwrap_or(existing);
    let lease = state.lease(&canon, Lease::Exclusive).await;
    let reopen_root = canon.clone();
    let reopened = run_blocking("The Overleaf download", move || {
        overleaf::reopen_local_copy(
            &config,
            &reopen_root,
            &project_id,
            Some(&name),
            access_level.as_deref(),
        )?;
        overleaf::remember_download_parent(&config, &parent);
        Ok(reopen_root)
    })
    .await;
    drop(lease);
    state.retire_unused_projects();
    settled(app, reopened).await
}

#[tauri::command]
pub async fn overleaf_set_sync_track_changes(
    state: State<'_, AppState>, window: Window, project_root: String, enabled: bool,
) -> Result<(), String> {
    let _lease = state.lease(&project_root, Lease::Exclusive).await;
    let root = scoped_root(&state, &window, &project_root)?;
    run_blocking("Overleaf Track Changes setting", move || {
        overleaf::set_sync_track_changes(&root, enabled)
    })
    .await
}

/// Enable or disable auto-moving Agent edits to Overleaf suggestions.
#[tauri::command]
pub async fn overleaf_set_auto_move_agent_edits(
    state: State<'_, AppState>, window: Window, project_root: String, enabled: bool,
) -> Result<(), String> {
    let _lease = state.lease(&project_root, Lease::Exclusive).await;
    let root = scoped_root(&state, &window, &project_root)?;
    run_blocking("Overleaf Agent Track Changes setting", move || {
        overleaf::set_auto_move_agent_edits(&root, enabled)
    })
    .await
}

/// Probe whether the linked Overleaf project supports native Track Changes.
#[tauri::command]
pub async fn overleaf_probe_track_changes(
    app: AppHandle, state: State<'_, AppState>, window: Window, project_root: String,
) -> Result<crate::overleaf_rt::TrackChangesCapability, String> {
    let expected_project_id = {
        let root = scoped_root(&state, &window, &project_root)?;
        run_blocking("Overleaf project link", move || overleaf::project_link(&root))
            .await?
            .map(|link| link.project_id)
    };
    let (probed_project_id, capability) = rest_call(
        &app,
        &state,
        &window,
        &project_root,
        TASK,
        overleaf::probe_track_changes_capability_with_project,
    )
    .await?;
    if expected_project_id.as_deref() != Some(probed_project_id.as_str()) {
        return Ok(crate::overleaf_rt::TrackChangesCapability::Unknown);
    }
    let _lease = state.lease(&project_root, Lease::Exclusive).await;
    let root = scoped_root(&state, &window, &project_root)?;
    let check_root = root.clone();
    let current_project_id =
        run_blocking("Overleaf project link", move || overleaf::project_link(&check_root))
            .await?
            .map(|link| link.project_id);
    if current_project_id.as_deref() != Some(probed_project_id.as_str()) {
        return Ok(crate::overleaf_rt::TrackChangesCapability::Unknown);
    }
    if capability != crate::overleaf_rt::TrackChangesCapability::Unknown {
        if let Err(err) = run_blocking("Overleaf Track Changes capability", move || {
            overleaf::record_track_changes_capability_for_project(
                &root,
                &probed_project_id,
                capability,
            )
        })
        .await
        {
            tracing::warn!(error = %err, "Could not persist Overleaf Track Changes capability");
        }
    }
    Ok(capability)
}

/// Check local Track Changes hunks against Overleaf's text and open suggestions.
#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn overleaf_check_review_conflicts(
    app: AppHandle, state: State<'_, AppState>, window: Window, project_root: String, path: String,
    base: String, current: String, hunks: Vec<overleaf::LocalHunkInput>,
) -> Result<Vec<overleaf::HunkConflictReport>, String> {
    let (_, _, reports) =
        leased_rest_call(&app, &state, &window, &project_root, TASK, move |config, root| {
            overleaf::check_file_review_conflicts(config, root, &path, &base, &current, &hunks)
        })
        .await?;
    Ok(reports)
}

/// Promote local tracked-change hunks to Overleaf suggestions (`meta.tc`).
#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn overleaf_promote_hunks(
    app: AppHandle, state: State<'_, AppState>, window: Window, project_root: String, path: String,
    base: String, current: String, hunks: Vec<overleaf::LocalHunkInput>,
    resolution: Option<overleaf::ConflictResolution>,
) -> Result<overleaf::PromoteOutcome, String> {
    let _lease = state.lease(&project_root, Lease::Exclusive).await;
    let config = overleaf_config_dir(&app)?;
    let root = scoped_root(&state, &window, &project_root)?;
    let result = run_blocking(TASK, move || {
        overleaf::promote_file_hunks(&config, &root, &path, &base, &current, &hunks, resolution)
    })
    .await;
    settled(&app, result).await
}
