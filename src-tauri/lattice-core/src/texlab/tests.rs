use super::*;

#[test]
fn later_publication_clears_stale_diagnostics() {
    let uri = "file:///tmp/paper/main.tex";
    let messages = [
        json!({"method": "textDocument/publishDiagnostics", "params": {
            "uri": uri, "diagnostics": [{"message": "Undefined reference `fixed'."}]
        }}),
        json!({"id": 9, "result": {"contents": "hover text"}}),
        json!({"id": "server-request", "method": "workspace/configuration", "params": {"items": []}}),
        json!({"method": "textDocument/publishDiagnostics", "params": {
            "uri": "file:///tmp/paper/other.tex", "diagnostics": [{"message": "Other file warning"}]
        }}),
        json!({"method": "textDocument/publishDiagnostics", "params": {
            "uri": uri, "diagnostics": []
        }}),
    ];
    let wire = messages
        .iter()
        .map(|message| {
            let body = message.to_string();
            format!("Content-Length: {}\r\n\r\n{}", body.len(), body)
        })
        .collect::<String>();
    let (sender, updates) = mpsc::channel();
    let subscription = Arc::new(Mutex::new(Some(DiagnosticSubscription {
        uri: uri.to_string(),
        relative: "main.tex".to_string(),
        publish: Box::new(move |items| {
            sender.send(items).unwrap();
        }),
    })));
    let stdin = Arc::new(Mutex::new(Vec::new()));
    let responses =
        read_messages(std::io::Cursor::new(wire.into_bytes()), Arc::clone(&stdin), subscription);
    let first = updates.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(first[0].message, "Undefined reference `fixed'.");
    // No further client request is needed to receive the correction, and
    // an interleaved hover response must not swallow either publication.
    assert!(updates.recv_timeout(Duration::from_secs(2)).unwrap().is_empty());
    assert!(updates.try_recv().is_err());
    let reply = read_message(&mut std::io::Cursor::new(stdin.lock().unwrap().clone())).unwrap();
    assert_eq!(reply, json!({"jsonrpc": "2.0", "id": "server-request", "result": null}));
    assert_eq!(responses.recv_timeout(Duration::from_secs(2)).unwrap().unwrap()["id"], 9);
}

#[test]
fn maps_publish_diagnostics_payload() {
    let item = |line: u32, end: u32, severity: u32, message: &str| {
        json!({
            "range": { "start": { "line": line, "character": 0 }, "end": { "line": line, "character": end } },
            "severity": severity,
            "message": message
        })
    };
    let message = json!({ "params": {
        "uri": "file:///tmp/paper/main.tex",
        "diagnostics": [
            item(3, 5, 1, "Undefined control sequence."),
            item(10, 1, 2, "Package natbib Warning: Citation undefined."),
            item(12, 8, 4, "Unused label 'fig:native-umm'."),
            item(0, 1, 2, "Package epstopdf Warning: Shell escape feature is not enabled."),
            item(1, 1, 2, "LaTeX Warning: Label(s) may have changed. Rerun to get cross-references right."),
        ]
    }});
    let diagnostics =
        publish_diagnostics_for(&message, "file:///tmp/paper/main.tex", "main.tex").unwrap();
    assert!(diagnostics.iter().all(|item| item.file.as_deref() == Some("main.tex")));
    // Positions become 1-based; the pass-noise warning is dropped, the
    // epstopdf one is kept (it says why an EPS figure is missing), and a
    // Hint-severity lint (unused label) surfaces as a warning, not info.
    let summary = diagnostics
        .iter()
        .map(|item| (item.level.as_str(), item.line, item.column, item.end_column))
        .collect::<Vec<_>>();
    assert_eq!(
        summary,
        [
            ("error", Some(4), Some(1), Some(6)),
            ("warning", Some(11), Some(1), Some(2)),
            ("warning", Some(13), Some(1), Some(9)),
            ("warning", Some(1), Some(1), Some(2)),
        ]
    );
}

#[test]
fn maps_uris_completion_and_definition_payloads() {
    let root = crate::test_support::TempDir::new("texlab-uri");
    let uri = path_to_uri(&root.join("my paper/main.tex"));
    assert!(uri.starts_with("file:///") && uri.ends_with("/my%20paper/main.tex"), "{uri}");

    let completions = map_completions(Some(&json!([
        {
            "label": "\\usepackage",
            "kind": 14,
            "detail": "latex",
            "insertText": "\\usepackage{$0}",
            "documentation": { "value": "Load a package" }
        }
    ])));
    assert_eq!(completions.len(), 1);
    assert_eq!(completions[0].label, "\\usepackage");
    assert_eq!(completions[0].kind.as_deref(), Some("keyword"));
    assert_eq!(completions[0].documentation.as_deref(), Some("Load a package"));

    let hover = map_hover(Some(&json!({
        "contents": { "kind": "markdown", "value": "Package amsmath" }
    })));
    assert_eq!(hover.unwrap().contents, "Package amsmath");

    let paper = root.join("paper");
    std::fs::create_dir_all(paper.join("sections")).unwrap();
    std::fs::write(paper.join("sections/intro.tex"), "Introduction").unwrap();
    let location = map_definition(
        Some(&json!({
            "uri": path_to_uri(&root.join("paper/sections/intro.tex")),
            "range": { "start": { "line": 4, "character": 0 }, "end": { "line": 4, "character": 1 } }
        })),
        &canonical(&paper),
    )
    .unwrap();
    assert_eq!(location.path, "sections/intro.tex");
    assert_eq!(location.line, 5);
}

#[test]
fn returns_empty_when_texlab_missing() {
    // If texlab is installed locally this still returns Ok; only asserts API shape.
    let parent = crate::test_support::TempDir::new("texlab");
    let root = crate::project::create(&parent, "paper").unwrap();
    let mut pool = TexlabPool::default();
    let result = pool.diagnostics(
        &root,
        "main.tex",
        "\\documentclass{article}\n\\begin{document}\nHi\n\\end{document}\n",
        |_| {},
    );
    assert!(result.is_ok());
    pool.reset();
}

#[test]
fn a_repeated_start_failure_is_logged_once() {
    let parent = crate::test_support::TempDir::new("texlab-start");
    let missing = parent.join("missing");
    let mut pool = TexlabPool::default();
    let ((), capture) = crate::wide_event::tests::capture(|| {
        for _ in 0..3 {
            assert!(pool.live_for(&missing, "start").is_err());
        }
    });
    let events = capture.events();
    assert_eq!(events.len(), 1, "{events:?}");
    assert_eq!(events[0]["event"], "texlab.start");
    assert_eq!(events[0]["error_kind"], "texlab_missing");
}

#[test]
fn answers_without_the_text_only_at_the_revision_texlab_holds() {
    if !commands::available("texlab") {
        return;
    }
    let parent = crate::test_support::TempDir::new("texlab-revision");
    let root = crate::project::create(&parent, "paper").unwrap();
    let text = "\\documentclass{article}\n\\begin{document}\n\\sec\n\\end{document}\n";
    let at =
        |text, revision| DocumentAt { path: "main.tex", text, revision, line: 3, character: 5 };
    let mut pool = TexlabPool::default();
    assert!(!pool.completion(&root, &at(Some(text), Some(1))).unwrap().is_empty());
    // The revision TexLab holds needs no text.
    assert!(!pool.completion(&root, &at(None, Some(1))).unwrap().is_empty());
    // Another revision, or none, does.
    assert_eq!(pool.completion(&root, &at(None, Some(2))).unwrap_err(), NEEDS_TEXT);
    assert_eq!(pool.completion(&root, &at(None, None)).unwrap_err(), NEEDS_TEXT);
    // So does any revision once another sync has replaced TexLab's copy.
    pool.diagnostics(&root, "main.tex", text, |_| {}).unwrap();
    assert_eq!(pool.completion(&root, &at(None, Some(1))).unwrap_err(), NEEDS_TEXT);
    // And a restarted TexLab, which holds nothing.
    pool.completion(&root, &at(Some(text), Some(3))).unwrap();
    pool.reset();
    assert_eq!(pool.completion(&root, &at(None, Some(3))).unwrap_err(), NEEDS_TEXT);
    pool.reset();
}

#[test]
#[ignore = "requires an installed TexLab and filesystem watcher"]
fn real_texlab_updates_source_and_build_log_while_idle() {
    let root = crate::test_support::TempDir::new("texlab-live");
    let text = "\\documentclass{article}\n\\begin{document}\nSee \\ref{fixed}.\n\\end{document}\n";
    root.write("main.tex", text);
    root.write("main.log", "");
    let (sender, updates) = mpsc::channel();
    let mut pool = TexlabPool::default();
    let publish = sender.clone();
    pool.diagnostics(&root, "main.tex", text, move |items| {
        let _ = publish.send(items);
    })
    .unwrap();
    let await_diagnostics = |matches: &dyn Fn(&[Diagnostic]) -> bool| {
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            let items = updates
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .expect("TexLab did not publish the expected update");
            eprintln!("TexLab: {:?}", items.iter().map(|item| &item.message).collect::<Vec<_>>());
            if matches(&items) {
                break;
            }
        }
    };
    await_diagnostics(&|items| {
        items.iter().any(|item| item.message.to_lowercase().contains("undefined reference"))
    });
    let fixed = text.replace("See", "\\label{fixed} See");
    root.write("main.tex", &fixed);
    pool.diagnostics(&root, "main.tex", &fixed, move |items| {
        let _ = sender.send(items);
    })
    .unwrap();
    await_diagnostics(&|items| items.is_empty());
    // A build can finish long after the last edit. No IPC sync is made
    // below: both the new log error and its removal must arrive as pushes.
    root.write("main.log", "(./main.tex\n! Undefined control sequence.\nl.3 \\badcommand\n)\n");
    await_diagnostics(&|items| {
        items.iter().any(|item| item.message.contains("Undefined control sequence"))
    });
    root.write("main.log", "");
    await_diagnostics(&|items| items.is_empty());
    pool.reset();
}
