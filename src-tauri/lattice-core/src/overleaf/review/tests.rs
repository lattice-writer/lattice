use super::capability::*;
use super::*;

/// The real `/ranges` payload, taken verbatim from overleaf.com with one
/// comment in the project: every document is listed whether or not it has
/// anything in it, and the comment's `op` is the same `{p, c, t}` shape
/// the editing channel sends.
#[test]
fn comment_anchors_name_the_document_each_thread_lives_in() {
    let body = json!([
        { "id": "6a5acedf2b1182598e0ae369", "ranges": {} },
        { "id": "6a5acedf2b1182598e0ae36a", "ranges": { "comments": [] } },
        { "id": "6a5acedf2b1182598e0ae36b", "ranges": { "comments": [{
            "id": "6a18a500005eedc0ffee1234",
            "metadata": { "ts": "2026-07-25T01:55:50.719Z", "user_id": "65103fad2765" },
            "op": { "c": "\\documentcla", "p": 0, "t": "6a18a500005eedc0ffee1234" },
        }] } },
    ]);
    assert_eq!(
        parse_comment_anchors(&body),
        vec![OverleafCommentAnchor {
            thread_id: "6a18a500005eedc0ffee1234".to_string(),
            doc_id: "6a5acedf2b1182598e0ae36b".to_string(),
            position: 0,
            quote: "\\documentcla".to_string(),
        }]
    );

    // The quote travels packed the same way document text does, so a
    // comment on non-ASCII text has to be unpacked or it reads as mojibake.
    let packed: String = "第三节".as_bytes().iter().map(|b| *b as char).collect();
    let chinese = json!([{ "id": "d1", "ranges": { "comments": [{ "op": { "c": packed, "p": 12, "t": "t1" } }] } }]);
    assert_eq!(parse_comment_anchors(&chinese)[0].quote, "第三节");
}

/// Both halves of a real `/updates` entry, taken verbatim from
/// overleaf.com: an upload leaves `pathnames` empty and records what it
/// did in `project_ops`, so a timeline reading only `pathnames` shows it
/// as an update that touched nothing.
#[test]
fn history_update_paths_include_file_operations() {
    let doc_edit =
        json!({ "fromV": 65, "toV": 67, "pathnames": ["neurips_2026.tex"], "labels": [] });
    let upload = json!({
        "fromV": 43, "toV": 45, "pathnames": [], "labels": [],
        "project_ops": [
            { "atV": 44, "add": { "pathname": "figures/loss.png" } },
            { "atV": 43, "remove": { "pathname": "figures/old.png" } },
        ],
    });
    // A rename is listed under where the file ended up, and a path that
    // appears in both fields is only listed once.
    let mixed = json!({
        "fromV": 1, "toV": 3, "pathnames": ["main.tex"], "labels": [],
        "project_ops": [
            { "atV": 2, "rename": { "pathname": "draft.tex", "newPathname": "final.tex" } },
            { "atV": 3, "add": { "pathname": "main.tex" } },
        ],
    });
    for (update, expected) in [
        (doc_edit, vec!["neurips_2026.tex"]),
        (upload, vec!["figures/loss.png", "figures/old.png"]),
        (mixed, vec!["main.tex", "final.tex"]),
    ] {
        assert_eq!(update_paths(&update), expected);
    }
}

#[test]
fn overleaf_threads_parse_with_resolution_and_authorship() {
    let body = json!({
        "thread-old": {
            "messages": [
                {"id": "c1", "content": "tighten this", "timestamp": 1_000i64,
                 "user": {"first_name": "Ada", "last_name": "Lovelace", "email": "ada@example.edu"}},
            ],
            "resolved": true,
            "resolved_at": "2026-07-01T10:00:00Z",
            "resolved_by_user": {"firstName": "Robin", "email": "researcher@example.edu"},
        },
        "thread-new": {
            "messages": [
                {"_id": "c2", "content": "who owns this?", "timestamp": 2_000i64,
                 "user": {"email": "sam@example.edu"}},
                {"_id": "c3", "content": "me", "timestamp": 3_000i64,
                 "user": {"first_name": "Robin", "email": "RESEARCHER@example.edu"}},
            ],
        },
    });
    let threads = parse_threads(&body, Some("researcher@example.edu"));

    // Most recently discussed first: that is what someone is waiting on.
    assert_eq!(threads.len(), 2);
    let (new, old) = (&threads[0], &threads[1]);
    assert_eq!(new.id, "thread-new");
    assert!(!new.resolved);
    assert_eq!(new.messages.len(), 2);
    // No name at all falls back to the address rather than showing blank.
    assert_eq!(new.messages[0].author_name, "sam@example.edu");
    assert!(!new.messages[0].mine);
    // Our own message is ours regardless of how the address is cased.
    assert!(new.messages[1].mine);

    assert_eq!(old.id, "thread-old");
    assert!(old.resolved);
    assert_eq!(old.resolved_by.as_deref(), Some("Robin"));
    assert_eq!(old.resolved_at.as_deref(), Some("2026-07-01T10:00:00Z"));
    assert_eq!(old.messages[0].author_name, "Ada Lovelace");

    // An Overleaf without the review panel answers with nothing at all.
    assert!(parse_threads(&json!({}), None).is_empty());
    assert!(parse_threads(&json!(null), None).is_empty());
}

#[test]
fn capability_probe_helpers_fail_closed_on_redirects_and_bad_payloads() {
    use crate::overleaf_rt::{TrackChangesCapability, SESSION_EXPIRED};
    assert!(is_auth_redirect("/idp/profile/SAML2/Redirect/SSO"));
    assert!(is_auth_redirect("/Users/SignIn"));
    assert!(is_auth_redirect("/oauth/authorize"));
    assert!(!is_auth_redirect("/project/abc123"));

    assert_eq!(classify_users_response(&json!([null])), TrackChangesCapability::Unknown);
    assert_eq!(classify_users_response(&json!(["err"])), TrackChangesCapability::Unknown);
    assert_eq!(classify_users_response(&json!({"users": [null]})), TrackChangesCapability::Unknown);
    assert_eq!(classify_users_response(&json!([{"_id": "u1"}])), TrackChangesCapability::Supported);

    let idp = reqwest::Url::parse("https://idp.example.edu/idp/SSO").unwrap();
    assert_eq!(
        verify_project_page_response("https://overleaf.example.edu", "p1", &idp, StatusCode::OK),
        Err(SESSION_EXPIRED.to_string())
    );
    let dashboard = reqwest::Url::parse("https://overleaf.example.edu/project").unwrap();
    assert_eq!(
        verify_project_page_response(
            "https://overleaf.example.edu",
            "p1",
            &dashboard,
            StatusCode::OK
        ),
        Ok(TrackChangesCapability::Unknown)
    );
    let ok = reqwest::Url::parse("https://overleaf.example.edu/project/p1/").unwrap();
    assert_eq!(
        verify_project_page_response("https://overleaf.example.edu", "p1", &ok, StatusCode::OK),
        Ok(TrackChangesCapability::Unsupported)
    );
    // Round 4 H3-1: cross-origin redirect with HTTP 500 still maps to SESSION_EXPIRED;
    // expanded auth paths and captive-portal HTML check hold.
    assert!(is_auth_redirect("/sign-in"));
    assert!(is_auth_redirect("/idp/profile/redirect"));
    assert!(is_auth_redirect("/sessions/new"));
    assert!(is_auth_redirect("/realms/org/protocol/openid-connect/auth"));
    assert!(!is_auth_redirect("/project/case-study"));
    assert!(!is_auth_redirect("/project/authors"));
    assert_eq!(
        verify_project_page_response(
            "https://overleaf.example.edu",
            "p1",
            &idp,
            StatusCode::INTERNAL_SERVER_ERROR
        ),
        Err(SESSION_EXPIRED.to_string())
    );
    assert!(!is_overleaf_project_html(Some("application/json"), "ol-csrfToken", "p1"));
    assert!(!is_overleaf_project_html(
        Some("text/html"),
        "<html>Captive portal overleaf p1</html>",
        "p1"
    ));
    assert!(!is_overleaf_project_html(
        Some("text/html; charset=utf-8"),
        "<meta name=\"ol-csrfToken\" content=\"x\">",
        "p1"
    ));
    assert!(!is_overleaf_project_html(
        Some("text/html; charset=utf-8"),
        "<meta name=\"ol-csrfToken\" content=\"x\"><meta name=\"ol-user_id\" content=\"anonymous-user\">",
        "p1"
    ));
    assert!(!is_overleaf_project_html(
        Some("text/html; charset=utf-8"),
        "<meta name=\"ol-csrfToken\" content=\"x\"><meta name=\"ol-user\" content=\"{}\">",
        "p1"
    ));
    assert!(is_overleaf_project_html(
        Some("text/html; charset=utf-8"),
        "<meta name=\"ol-csrfToken\" content=\"x\"><meta name=\"ol-user\" content=\"{&quot;id&quot;:&quot;u1&quot;}\">",
        "p1"
    ));
    assert!(is_overleaf_project_html(
        Some("text/html; charset=utf-8"),
        "<meta name=\"ol-csrfToken\" content=\"x\"><meta name=\"ol-user_id\" content=\"u1\">",
        "p1"
    ));
    assert!(is_overleaf_project_html(
        Some("text/html; charset=utf-8"),
        "<meta name=\"ol-csrfToken\" content=\"x\"><meta name=\"ol-usersEmail\" content=\"a@b.edu\">",
        "p1"
    ));
    assert!(!is_overleaf_project_html(
        Some("text/html; charset=utf-8"),
        "<meta name=\"ol-csrfToken\" content=\"x\"><meta name=\"ol-user_id\" content=\"anonymous-user\"><meta name=\"ol-user\" content=\"{&quot;id&quot;:&quot;u1&quot;}\">",
        "p1"
    ));
    assert!(!is_overleaf_project_html(
        Some("text/html; charset=utf-8"),
        "<meta name=\"ol-csrfToken\" content=\"x\"><meta name=\"ol-user\" content=\"{&quot;id&quot;:&quot;anonymous-user&quot;,&quot;email&quot;:&quot;not-an-email&quot;}\">",
        "p1"
    ));
}

#[test]
fn probe_track_changes_rejects_redirected_200_402_403_and_404_paths() {
    let server = crate::overleaf::test_support::Mock::project(&[]).serve();
    let config = crate::overleaf::test_support::signed_in(&server.base);
    let root = crate::overleaf::test_support::linked_root(&[], &[]);
    // Serve redirects from /project/proj-1/changes/users -> /other/users returning 200, 402, 403, and 404.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = std::thread::spawn(move || {
        for status_and_body in [
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 14\r\nConnection: close\r\n\r\n[{\"_id\":\"u1\"}]",
            "HTTP/1.1 402 Payment Required\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            "HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        ] {
            if let Ok((mut s, _)) = listener.accept() {
                let mut buf = [0u8; 4096];
                let _ = std::io::Read::read(&mut s, &mut buf);
                let resp = "HTTP/1.1 302 Found\r\nLocation: /other/users\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                let _ = std::io::Write::write_all(&mut s, resp.as_bytes());
            }
            if let Ok((mut s, _)) = listener.accept() {
                let mut buf = [0u8; 4096];
                let _ = std::io::Read::read(&mut s, &mut buf);
                let _ = std::io::Write::write_all(&mut s, status_and_body.as_bytes());
            }
        }
    });
    let mock_base = format!("http://{addr}");
    let config2 = crate::overleaf::test_support::signed_in(&mock_base);
    crate::overleaf::test_support::edit_state(&root, |st| st.host = mock_base.clone());
    for _ in 0..4 {
        let cap = probe_track_changes_capability(&config2, &root).unwrap();
        assert_eq!(cap, crate::overleaf_rt::TrackChangesCapability::Unknown);
    }
    let _ = (config, handle.join());
}

/// Reads the real project's Overleaf history. This is the surface that is
/// least visible in the open source — several endpoints only exist as
/// calls the browser makes — so its shapes are worth confirming.
#[test]
#[ignore = "reads overleaf.com with the signed-in session"]
fn reads_the_real_project_history() {
    let (config, root) = crate::overleaf_rt::tests::live_project();
    let (updates, next) = history_updates(&config, &root, None, 10).expect("updates");
    println!("{} updates, next page before {next:?}", updates.len());
    assert!(!updates.is_empty(), "a synced project has history");
    let newest = &updates[0];
    assert!(newest.to_version >= newest.from_version);
    assert!(newest.end_ts > 0, "timestamps should be milliseconds");

    // The file tree as it stood at one version.
    let files = history_files(&config, &root, newest.from_version, newest.to_version)
        .expect("filetree diff");
    let listed = files.get("diff").and_then(Value::as_array).map_or(0, Vec::len);
    assert!(listed > 0, "entries in the tree across that range");

    // And the text diff for one file it touched.
    if let Some(path) = newest.paths.first() {
        let diff = history_diff(&config, &root, path, newest.from_version, newest.to_version)
            .expect("diff");
        assert!(diff.get("diff").is_some());
    }
}
