use super::*;

#[test]
fn kinds_follow_the_tauri_apps_paths() {
    for board in ["map.excalidraw", "a/B.EXCALIDRAW"] {
        assert_eq!(StructuredKind::of(board), Some(StructuredKind::Board));
    }
    assert_eq!(
        StructuredKind::of("figures/map.excalidraw"),
        Some(StructuredKind::Board)
    );
    assert_eq!(
        StructuredKind::of("data/results.lattice-sheet"),
        Some(StructuredKind::Sheet)
    );
    assert_eq!(
        StructuredKind::of("slides/understanding-attention/index.tsx"),
        Some(StructuredKind::Deck)
    );
    assert_eq!(StructuredKind::of("slides/a/b/index.tsx"), None);
    assert_eq!(StructuredKind::of("main.tex"), None);
    assert_eq!(StructuredKind::of("results.csv"), None);
}

#[test]
fn an_xlsx_export_names_its_destination_and_carries_its_bytes() {
    let engine = base64::engine::general_purpose::STANDARD;
    let payload = json!({
        "headers": { "x-xlsx-destination": engine.encode("/tmp/结果.xlsx") },
        "base64": engine.encode(b"PK\x03\x04"),
    });
    let (destination, bytes) = xlsx_request(&payload).unwrap();
    assert_eq!(destination, PathBuf::from("/tmp/结果.xlsx"));
    assert_eq!(bytes, b"PK\x03\x04");
    assert!(xlsx_request(&json!({ "base64": "" })).is_err());
    assert!(
        xlsx_request(&json!({ "headers": { "x-xlsx-destination": engine.encode("/x.xlsx") } }))
            .is_err()
    );
}
