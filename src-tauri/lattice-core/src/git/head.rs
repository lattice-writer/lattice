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

/// Of `paths`, those that are as HEAD has them.
pub fn committed_paths(root: &Path, paths: &[String]) -> Vec<String> {
    let listed = |args: &[&str]| -> Option<Vec<String>> {
        let mut args: Vec<&str> = args.to_vec();
        args.push("--");
        args.extend(paths.iter().map(String::as_str));
        let out = git_output(root, &args).ok()?;
        Some(out.split('\0').filter(|path| !path.is_empty()).map(String::from).collect())
    };
    if paths.is_empty() {
        return Vec::new();
    }
    let (Some(committed), Some(changed)) = (
        listed(&["--literal-pathspecs", "ls-tree", "-r", "-z", "--name-only", "HEAD"]),
        listed(&["--literal-pathspecs", "diff", "--name-only", "--relative", "-z", "HEAD"]),
    ) else {
        return Vec::new();
    };
    committed.into_iter().filter(|path| !changed.contains(path)).collect()
}
