use super::*;

fn base_link() -> OverleafLink {
    OverleafLink {
        project_id: "p1".into(),
        project_name: "Paper".into(),
        host: "https://www.overleaf.com".into(),
        last_sync: None,
        paused: false,
        sync_via: SyncVia::Rest,
        permission: Some("owner".into()),
        sync_track_changes: false,
        auto_move_agent_edits: false,
        track_changes_capability: Some("supported".into()),
        track_changes_checked_at: None,
        unpromoted_track_changes_paths: Vec::new(),
        accepted_unpromoted_paths: Vec::new(),
    }
}

fn connected_status() -> OverleafStatus {
    OverleafStatus {
        connected: true,
        expired: false,
        host: "https://www.overleaf.com".into(),
        email: Some("me@example.edu".into()),
        name: Some("Me".into()),
    }
}

#[test]
fn evaluates_all_precheck_states_in_priority_order() {
    assert_eq!(
        evaluate_availability(
            None,
            None,
            OverleafSyncMode::Live,
            ChannelStatus::Off,
            None,
            false,
            None,
            TrackChangesCapability::Unknown,
            false
        ),
        OverleafTrackChangesAvailability::NotLinked
    );

    let mut git_link = base_link();
    git_link.sync_via = SyncVia::Git;
    assert_eq!(
        evaluate_availability(
            Some(&git_link),
            None,
            OverleafSyncMode::Live,
            ChannelStatus::Off,
            None,
            false,
            None,
            TrackChangesCapability::Supported,
            false
        ),
        OverleafTrackChangesAvailability::GitBridge
    );

    let mut paused = base_link();
    paused.paused = true;
    assert_eq!(
        evaluate_availability(
            Some(&paused),
            Some(&connected_status()),
            OverleafSyncMode::Live,
            ChannelStatus::Live,
            None,
            false,
            Some(Permission::Owner),
            TrackChangesCapability::Supported,
            false
        ),
        OverleafTrackChangesAvailability::SyncPaused
    );

    let mut expired = connected_status();
    expired.expired = true;
    assert_eq!(
        evaluate_availability(
            Some(&base_link()),
            Some(&expired),
            OverleafSyncMode::Live,
            ChannelStatus::Live,
            None,
            false,
            Some(Permission::Owner),
            TrackChangesCapability::Supported,
            false
        ),
        OverleafTrackChangesAvailability::SessionExpired
    );

    let mut other_host = connected_status();
    other_host.host = "https://selfhosted.example".into();
    assert!(matches!(
        evaluate_availability(
            Some(&base_link()),
            Some(&other_host),
            OverleafSyncMode::Live,
            ChannelStatus::Live,
            None,
            false,
            Some(Permission::Owner),
            TrackChangesCapability::Supported,
            false
        ),
        OverleafTrackChangesAvailability::HostMismatch { .. }
    ));

    assert_eq!(
        evaluate_availability(
            Some(&base_link()),
            Some(&connected_status()),
            OverleafSyncMode::Manual,
            ChannelStatus::Live,
            None,
            false,
            Some(Permission::Owner),
            TrackChangesCapability::Supported,
            false
        ),
        OverleafTrackChangesAvailability::ManualSyncMode
    );

    assert_eq!(
        evaluate_availability(
            Some(&base_link()),
            Some(&connected_status()),
            OverleafSyncMode::Live,
            ChannelStatus::Connecting,
            None,
            false,
            Some(Permission::Owner),
            TrackChangesCapability::Supported,
            false
        ),
        OverleafTrackChangesAvailability::Checking
    );

    assert!(matches!(
        evaluate_availability(
            Some(&base_link()),
            Some(&connected_status()),
            OverleafSyncMode::Live,
            ChannelStatus::Error,
            None,
            false,
            Some(Permission::Owner),
            TrackChangesCapability::Supported,
            false
        ),
        OverleafTrackChangesAvailability::ChannelOffline { .. }
    ));

    assert_eq!(
        evaluate_availability(
            Some(&base_link()),
            Some(&connected_status()),
            OverleafSyncMode::Live,
            ChannelStatus::Live,
            None,
            false,
            Some(Permission::ReadOnly),
            TrackChangesCapability::Supported,
            false
        ),
        OverleafTrackChangesAvailability::ReadOnly
    );

    assert_eq!(
        evaluate_availability(
            Some(&base_link()),
            Some(&connected_status()),
            OverleafSyncMode::Live,
            ChannelStatus::Live,
            None,
            false,
            Some(Permission::Owner),
            TrackChangesCapability::Unsupported,
            false
        ),
        OverleafTrackChangesAvailability::PlanUnsupported
    );

    assert_eq!(
        evaluate_availability(
            Some(&base_link()),
            Some(&connected_status()),
            OverleafSyncMode::Live,
            ChannelStatus::Live,
            None,
            false,
            Some(Permission::Review),
            TrackChangesCapability::Supported,
            false
        ),
        OverleafTrackChangesAvailability::Available {
            remote_on: false,
            can_accept: false
        }
    );

    assert_eq!(
        evaluate_availability(
            Some(&base_link()),
            Some(&connected_status()),
            OverleafSyncMode::Live,
            ChannelStatus::Live,
            None,
            false,
            Some(Permission::Unknown),
            TrackChangesCapability::Supported,
            false
        ),
        OverleafTrackChangesAvailability::Checking
    );

    let mut unknown_cap = base_link();
    unknown_cap.track_changes_capability = None;
    assert_eq!(
        evaluate_availability(
            Some(&unknown_cap),
            Some(&connected_status()),
            OverleafSyncMode::Live,
            ChannelStatus::Live,
            None,
            false,
            Some(Permission::Owner),
            TrackChangesCapability::Unknown,
            false
        ),
        OverleafTrackChangesAvailability::Checking
    );

    assert_eq!(
        evaluate_availability(
            Some(&base_link()),
            Some(&connected_status()),
            OverleafSyncMode::Live,
            ChannelStatus::Live,
            None,
            false,
            Some(Permission::Owner),
            TrackChangesCapability::Supported,
            true
        ),
        OverleafTrackChangesAvailability::Available {
            remote_on: true,
            can_accept: true
        }
    );
}
