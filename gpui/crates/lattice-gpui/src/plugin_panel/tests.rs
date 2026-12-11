use super::*;

#[test]
fn two_plugins_never_share_an_origin() {
    assert_ne!(origin_host("acme.usage"), origin_host("acme.usage2"));
    assert_eq!(origin_host("acme.usage"), origin_host("acme.usage"));
    assert!(origin_host("a").starts_with("p-"));
}

#[test]
fn a_stamp_changes_when_a_file_is_edited_added_or_removed() {
    let dir = tempfile::tempdir().unwrap();
    let page = dir.path().join("panel.html");
    std::fs::write(&page, "one").unwrap();
    let first = folder_stamp(dir.path());
    // An edit changes only a modified time; set it, as a save later on does.
    let file = std::fs::File::options().write(true).open(&page).unwrap();
    file.set_modified(SystemTime::now() + Duration::from_secs(5))
        .unwrap();
    assert_ne!(first, folder_stamp(dir.path()));
    file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(1_000))
        .unwrap();
    let first = folder_stamp(dir.path());
    std::fs::write(dir.path().join("extra.css"), "x").unwrap();
    let added = folder_stamp(dir.path());
    assert_ne!(first, added);
    std::fs::remove_file(dir.path().join("extra.css")).unwrap();
    assert_ne!(added, folder_stamp(dir.path()));
    assert_eq!(folder_stamp(dir.path()), folder_stamp(dir.path()));
}

#[test]
fn a_refusal_reaches_the_page_with_its_code() {
    let error = PanelError::NotGranted {
        permission: "app-read: build-status".into(),
    };
    let json = failure_json(&error);
    assert_eq!(json["code"], "notGranted");
    assert!(json["message"].as_str().unwrap().contains("build-status"));
}

#[test]
fn the_icon_a_manifest_names_is_looked_up_or_the_plugin_mark() {
    assert_eq!(icon_of(Some("gauge")), Icon::GAUGE);
    assert_eq!(icon_of(Some("no-such-icon")), Icon::PUZZLE);
    assert_eq!(icon_of(None), Icon::PUZZLE);
}
