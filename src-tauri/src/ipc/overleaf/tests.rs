use super::*;

#[test]
fn full_overleaf_syncs_cannot_exhaust_the_download_allowance() {
    let now = Instant::now();

    assert!(full_sync_delay(None, now).is_zero());
    assert_eq!(full_sync_delay(Some(now - Duration::from_secs(3)), now), Duration::from_secs(4));
    assert!(full_sync_delay(Some(now - Duration::from_secs(7)), now).is_zero());
}

/// #670: deleting or creating a file waited behind a sync's whole
/// download for the project lease, minutes for a large project, and the
/// Overleaf delete dialog after it.
#[test]
fn file_writes_go_ahead_while_a_full_sync_downloads() {
    let state = AppState::from_environment();
    let root = "/project/a";
    tauri::async_runtime::block_on(async {
        let download = async {
            // What `delete_project_entry` and `create_project_entry` take.
            let write = state.structural_lease(root, Lease::Shared);
            tokio::time::timeout(Duration::from_secs(5), write)
                .await
                .map(drop)
                .map_err(|_| "a file write waited for the download".to_string())
        };
        let ((), _lease) = ahead_of_full_sync(&state, root, download).await.unwrap();
        // The rest of the sync still keeps file writes out.
        let write = state.lease(root, Lease::Shared);
        assert!(tokio::time::timeout(Duration::from_millis(100), write).await.is_err());
    });
}

/// The gate a ZIP download passes: the first goes straight through, one
/// within the gap of it waits out the rest, and the stamp is free to
/// read meanwhile.
#[test]
fn a_download_waits_out_the_gap_since_the_previous_one() {
    let started = Mutex::new(None);
    let at = Instant::now();
    wait_for_download_gap(&started);
    assert!(at.elapsed() < Duration::from_secs(1), "no download before this one");

    // As if the previous download started 6.5 s ago, half a second short
    // of the 7 s gap.
    *started.lock().unwrap() = Some(Instant::now() - Duration::from_millis(6500));
    let at = Instant::now();
    std::thread::scope(|scope| {
        let waiting = scope.spawn(|| wait_for_download_gap(&started));
        std::thread::sleep(Duration::from_millis(100));
        assert!(!waiting.is_finished(), "the gap is waited out");
        assert!(started.try_lock().is_ok(), "the stamp is not held while waiting");
    });
    assert!(at.elapsed() >= Duration::from_millis(500));
    assert!(at.elapsed() < Duration::from_secs(3));
}

#[test]
fn the_login_return_control_gets_its_page_and_text_as_data() {
    let login: tauri::Url = "https://www.overleaf.com/login".parse().unwrap();
    let script = login_return_script(&login, "返回 \"Overleaf\" 登录</script>");

    // The label is a JSON string handed to the script, never spliced in
    // as code, so no translation can break out of it.
    assert!(script.ends_with(
        r#"({"label":"返回 \"Overleaf\" 登录</script>","url":"https://www.overleaf.com/login"});"#
    ));
}
