//! What HEAD's last move was, for tracked changes: a file Git switched to a
//! committed version holds nothing of anyone's to review.

use std::path::Path;

use super::git_output;

/// HEAD's newest reflog entry, to tell two moves apart, and whether it put
/// other versions of files in the folder (a commit does not).
pub fn head_move(root: &Path) -> Option<(String, bool)> {
    let entry =
        git_output(root, &["reflog", "show", "-1", "--date=unix", "--format=%H %gd %gs", "HEAD"])
            .ok()?;
    let entry = entry.trim().to_string();
    let action = entry.splitn(3, ' ').nth(2)?;
    let switched = ["checkout", "reset", "merge", "pull", "rebase", "revert"]
        .iter()
        .any(|verb| action.starts_with(verb));
    Some((entry, switched))
}

/// The text `revision` has at `path`, as committed.
pub fn committed_text(root: &Path, revision: &str, path: &str) -> Option<String> {
    let bytes = super::show_blob_bytes(root, &super::blob_spec(revision, path))?;
    String::from_utf8(bytes).ok()
}

/// Of `paths`, those the move from `before` to `after` changed; with
/// `removed`, only those it took out of the tree.
pub fn paths_changed(
    root: &Path, before: &str, after: &str, removed: bool, paths: &[String],
) -> Vec<String> {
    let filter = if removed { "--diff-filter=D" } else { "--diff-filter=ACDMRT" };
    let args = ["diff", "--name-only", "--no-renames", filter, "--relative", "-z", before, after];
    listed(root, &args, paths).unwrap_or_default()
}

/// What a restore of `revision` produced among `paths`: each file the version
/// has, with its text there rather than as the disk holds it by now, and each
/// it lacks that is gone.
pub fn restored_files(
    root: &Path, revision: &str, paths: &[String],
) -> Vec<(String, Option<String>)> {
    let Some(held) = listed(root, &["ls-tree", "-r", "-z", "--name-only", revision], paths) else {
        return Vec::new();
    };
    paths
        .iter()
        .filter_map(|path| {
            if held.contains(path) {
                Some((path.clone(), Some(committed_text(root, revision, path)?)))
            } else {
                (!root.join(path).exists()).then(|| (path.clone(), None))
            }
        })
        .collect()
}

fn listed(root: &Path, args: &[&str], paths: &[String]) -> Option<Vec<String>> {
    if paths.is_empty() {
        return Some(Vec::new());
    }
    let mut all = vec!["--literal-pathspecs"];
    all.extend_from_slice(args);
    all.push("--");
    all.extend(paths.iter().map(String::as_str));
    let out = git_output(root, &all).ok()?;
    Some(out.split('\0').filter(|path| !path.is_empty()).map(String::from).collect())
}
