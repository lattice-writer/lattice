use super::tree::{scan_tree, tree_files, TreeView};
use crate::project::test_support::Fixture;

/// An agent's `cvpr/arxiv/build` vanished from the Project pane: `build`
/// and `dist` show like any folder, while sync and the other generated
/// folders stay out.
#[test]
fn build_and_dist_folders_show_in_the_project_pane_only() {
    let fixture = Fixture::empty("build-folders");
    let root = &fixture.root;
    for path in [
        "cvpr/arxiv/build/main.pdf",
        "cvpr/arxiv/dist/paper.txt",
        "cvpr/arxiv/figures/a.txt",
        "cvpr/arxiv/node_modules/x.txt",
        "cvpr/arxiv/target/y.txt",
    ] {
        fixture.write(path, b"content");
    }
    for view in [TreeView::Project, TreeView::ProjectWithHidden] {
        let tree = scan_tree(root, view).unwrap();
        let listed: Vec<&str> =
            tree_files(&tree).into_iter().map(|file| file.path.as_str()).collect();
        assert!(listed.contains(&"cvpr/arxiv/build/main.pdf"), "{view:?}");
        assert!(listed.contains(&"cvpr/arxiv/dist/paper.txt"), "{view:?}");
        assert!(!listed.iter().any(|path| path.contains("node_modules")), "{view:?}");
        assert!(!listed.iter().any(|path| path.contains("/target/")), "{view:?}");
    }
    let inventory = scan_tree(root, TreeView::Inventory).unwrap();
    let listed: Vec<&str> =
        tree_files(&inventory).into_iter().map(|file| file.path.as_str()).collect();
    assert_eq!(listed, vec!["cvpr/arxiv/figures/a.txt"]);
}
