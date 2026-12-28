//! What HEAD's last move was, for tracked changes: a file Git switched to a
//! committed version holds nothing of anyone's to review.

use std::path::Path;

use super::git_output;

/// How many of HEAD's moves are looked back over.
const MOVES: &str = "-50";

/// A move of HEAD that put other versions of files in the folder.
#[derive(Debug, PartialEq, Eq)]
pub struct HeadMove {
    /// The commits it went between.
    pub from: String,
    pub to: String,
    /// A merge or pull, which adds someone's work to the version here rather
    /// than switching to another.
    pub merged: bool,
}

/// HEAD's newest reflog entry, to hand back as `seen` next time, and the
/// moves after `seen`, oldest first (a commit writes no file, and a move that
/// ends where it began, like a stash's reset, brings no other version).
/// Without `seen` there is nothing to tell them from.
pub fn head_moves(root: &Path, seen: Option<&str>) -> Option<(String, Vec<HeadMove>)> {
    let log =
        git_output(root, &["reflog", "show", MOVES, "--date=unix", "--format=%H %gd %gs", "HEAD"])
            .ok()?;
    let entries: Vec<&str> = log.lines().map(str::trim).filter(|line| !line.is_empty()).collect();
    let newest = entries.first()?.to_string();
    let Some(seen) = seen else {
        return Some((newest, Vec::new()));
    };
    // Past the end of what is looked over: only the newest is certain.
    let since = entries.iter().position(|entry| *entry == seen).unwrap_or(1);
    let commit = |entry: &str| entry.split(' ').next().unwrap_or_default().to_string();
    let mut moves: Vec<HeadMove> = (entries.windows(2).take(since))
        .filter_map(|pair| {
            let action = pair[0].splitn(3, ' ').nth(2)?;
            let starts = |verbs: &[&str]| verbs.iter().any(|verb| action.starts_with(verb));
            // A pull that rebases switches like any rebase. Told to by the
            // config, its steps say only "pull (start)", "(pick)", "(finish)".
            let verb = action.split(':').next().unwrap_or_default();
            let rebasing = starts(&["pull"]) && verb.contains('(');
            let merged = starts(&["merge", "pull", "commit (merge)"]) && !rebasing;
            let switched = starts(&["checkout", "reset", "rebase", "revert", "pull"]);
            let elsewhere = commit(pair[1]) != commit(pair[0]);
            ((merged || switched) && elsewhere).then(|| HeadMove {
                from: commit(pair[1]),
                to: commit(pair[0]),
                merged,
            })
        })
        .collect();
    moves.reverse();
    Some((newest, moves))
}

/// The files the move from `before` to `after` renamed, as (from, to).
pub fn renamed_between(root: &Path, before: &str, after: &str) -> Vec<(String, String)> {
    let args =
        ["diff", "--name-status", "-M", "--diff-filter=R", "--relative", "-z", before, after];
    let out = git_output(root, &args).unwrap_or_default();
    let fields: Vec<&str> = out.split('\0').collect();
    // Each is a status, the old path and the new.
    let renames = fields.as_chunks::<3>().0.iter();
    renames.map(|[_, from, to]| (from.to_string(), to.to_string())).collect()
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
