use super::same_content;

#[test]
fn a_board_resaved_with_no_locked_selection_is_unchanged() {
    let file = |app: &str| format!(r#"{{"elements":[],"appState":{{{app}}}}}"#);
    let old = file(r#""gridSize":20"#);
    let same = |app| same_content("a.excalidraw", &old, &file(app));
    assert!(same(r#""gridSize":20,"lockedMultiSelections":{}"#));
    assert!(!same(r#""gridSize":20,"lockedMultiSelections":{"g":true}"#));
}
