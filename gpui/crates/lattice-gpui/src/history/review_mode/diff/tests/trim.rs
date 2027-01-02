use super::*;

#[test]
fn byte_trimmed_hunks_handle_boundaries_utf8_and_large_docs() {
    let cases = [
        ("", ""),
        ("", "added"),
        ("removed", ""),
        ("first\nsecond\n", "FIRST\nsecond\n"),
        ("first\nsecond", "first\nSECOND"),
        ("a\nb\n", "a\n\nb\n"),
        ("hello world\n", "hello brave world\n"),
        ("我们\n测试\n结束", "我们\n新测试\n结束"),
        ("e\u{0301}x\nkeep\n", "e\u{0301}y\nkeep\n"),
    ];
    for (base, current) in cases {
        let found = hunks(base, current);
        assert_eq!(
            apply(current, &reject_all_edits(base, &found)),
            base,
            "{base:?} -> {current:?}"
        );
        assert_eq!(
            accepted_base_of(base, current, &found),
            current,
            "{base:?} -> {current:?}"
        );
    }
    let mut base = String::with_capacity(220_000);
    for i in 0..4000 {
        base.push_str(&format!(
            "Paragraph line {i} with representative LaTeX content \\cite{{key{i}}}.\n"
        ));
    }
    let mut current = base.clone();
    let needle = "Paragraph line 2500 with representative LaTeX content";
    let start = current.find(needle).unwrap() + "Paragraph line 2500 with representative ".len();
    current.replace_range(start..start + "LaTeX".len(), "UPDATED");
    let started = std::time::Instant::now();
    let found = hunks(&base, &current);
    assert!(started.elapsed() < std::time::Duration::from_millis(50));
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].removed(&base), "LaTeX");
    assert_eq!(found[0].added(&current), "UPDATED");
    assert_eq!(hunk_at(&found, found[0].from, false), Some(0));
    assert_eq!(hunk_at(&found, 0, false), None);
    assert_eq!(hunk_at(&found, 0, true), Some(0));
    assert_eq!(hunk_at(&found, current.len(), true), None);
}
