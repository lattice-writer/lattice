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
