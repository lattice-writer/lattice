//! What a finished sync means to the writer, as the Tauri app words it: the
//! line it ends on (`overleaf-sync-summary.ts`), the warnings for what it
//! left undone (`overleaf-sync-warnings.ts`), the conflicts it left on disk
//! (`overleaf-sync-outcome.ts`), and how a failure reads
//! (`overleaf-sync-failures.ts`, `overleaf-realtime-model.ts`).

use std::time::Duration;

use lattice_core::overleaf::{ConflictSide, NameProblem, OverleafConflict, OverleafSyncResult};
use lattice_i18n::t;

/// Show every path inline for small batches; beyond this, summarize or list one
/// per line (`overleaf-path-summary.ts`).
pub(crate) const MAX_INLINE_PATHS: usize = 6;
const SHOWN_WHEN_TRUNCATED: usize = 5;

pub(crate) fn summarize_paths<S: AsRef<str>>(paths: &[S]) -> String {
    if paths.len() <= MAX_INLINE_PATHS {
        return paths
            .iter()
            .map(AsRef::as_ref)
            .collect::<Vec<_>>()
            .join(", ");
    }
    let names = paths[..SHOWN_WHEN_TRUNCATED]
        .iter()
        .map(AsRef::as_ref)
        .collect::<Vec<_>>()
        .join(", ");
    let count = paths.len() - SHOWN_WHEN_TRUNCATED;
    t!(
        "{names} and {count} more files",
        names = &names,
        count = count
    )
}

/// The line a finished sync ends on: what moved, or why nothing did. A file
/// held back still marked up is not synced, so it never reads as up to date,
/// whether this sync left it so (a git merge that stopped) or an earlier one
/// did.
pub fn summary(result: &OverleafSyncResult) -> String {
    let moved = moved_summary(result);
    // A co-author's files the writer's `.overleafignore` keeps from coming
    // down: said on every sync, so their absence here is explained.
    if result.not_pulled.is_empty() {
        return moved;
    }
    let files = summarize_paths(&result.not_pulled);
    let not_pulled = t!(
        "Not brought down, as .overleafignore asks: {files}.",
        files = &files
    );
    format!("{moved} {not_pulled}")
}

fn moved_summary(result: &OverleafSyncResult) -> String {
    let (pulled, pushed, merged) = (
        result.pulled.len(),
        result.pushed.len(),
        result.merged.len(),
    );
    if merged > 0 {
        return t!(
            "Overleaf: pulled {pulled}, pushed {pushed}, merged {merged}.",
            pulled = pulled,
            pushed = pushed,
            merged = merged
        );
    }
    if pulled > 0 || pushed > 0 {
        return t!(
            "Overleaf: pulled {pulled}, pushed {pushed}.",
            pulled = pulled,
            pushed = pushed
        );
    }
    let mut waiting: Vec<&str> = result
        .conflicts
        .iter()
        .map(|conflict| conflict.path.as_str())
        .collect();
    for path in &result.unresolved_conflicts {
        if !waiting.contains(&path.as_str()) {
            waiting.push(path);
        }
    }
    if waiting.is_empty() {
        t!("Overleaf: already up to date.").into()
    } else {
        let files = summarize_paths(&waiting);
        t!(
            "Overleaf: waiting on conflict resolution in {files}.",
            files = &files
        )
    }
}

/// One warning for something a finished sync left undone that would
/// otherwise look synced, with the file to resolve when it offers that.
#[derive(Debug, PartialEq)]
pub struct Warning {
    pub message: String,
    pub resolve: Option<String>,
}

/// What a finished sync left undone that would otherwise look synced: one
/// warning each, so the absence is not first discovered from the other side.
pub fn warnings(result: &OverleafSyncResult) -> Vec<Warning> {
    let mut said: Vec<String> = Vec::new();
    let files = summarize_paths(&result.skipped_large);
    if !files.is_empty() {
        said.push(t!(
            "Too large for Overleaf, so left on this machine: {files}.",
            files = &files
        ));
    }
    // A name Overleaf refuses would fail its upload and, with it, the sync:
    // the file stays here, named on every sync with what to rename.
    for skipped in &result.skipped_names {
        said.push(name_warning(&skipped.path, skipped.problem));
    }
    // A download that would have emptied or gutted files nobody changed on
    // Overleaf. Said once: the files simply stay, and the reason is that
    // Overleaf's own history does not confirm the change.
    let files = result.refused_incoming.join(", ");
    if !files.is_empty() {
        said.push(t!("Kept your copy of {files}. Overleaf sent these files empty or much smaller, but its history does not confirm the change. To take Overleaf's version anyway, delete the file here and sync again.", files = &files));
    }
    // Git sync sends commits, never loose edits, so what is not committed is
    // still only here. Said plainly: to the writer it looks synced.
    let files = summarize_paths(&result.uncommitted);
    if !files.is_empty() {
        said.push(t!(
            "Not sent to Overleaf, because they are not committed: {files}. Commit them, then sync again.",
            files = &files
        ));
    }
    // Without the live channel a document goes up whole, and someone's edit
    // reached the project while one did.
    let files = result.uploaded_over_edits.join(", ");
    if !files.is_empty() {
        said.push(t!("Someone edited the Overleaf project while {files} uploaded. An upload replaces the whole file, so it may have overwritten their latest typing there. Check the file's history on Overleaf to bring back anything missing.", files = &files));
    }
    // Overleaf keeps names apart that this Mac's disk treats as one.
    if !result.case_collisions.is_empty() {
        let pair_labels: Vec<String> = result
            .case_collisions
            .iter()
            .map(|pair| format!("{} / {}", pair.kept, pair.skipped))
            .collect();
        let pairs = summarize_paths(&pair_labels);
        said.push(t!("Overleaf has names that differ only in capitalization, which this Mac treats as the same name: {pairs}. Only the first of each pair syncs here. Rename one of them on Overleaf to sync both.", pairs = &pairs));
    }
    // Edited here and renamed or removed on Overleaf where the sync could
    // not follow: it waits, named on every sync while held.
    for file in &result.held_renames {
        said.push(t!("Overleaf renamed or removed {file} while it was edited here, and Lattice could not tell where the edit belongs, so it stays here unsent. Copy the edit into the right file, then delete {file} here.", file = file));
    }
    // A folder gone from Overleaf whose build outputs the sync cleared, kept
    // for the writer's own files in it.
    for kept in &result.kept_folders {
        let names = summarize_paths(&kept.files);
        said.push(t!("Overleaf no longer has the folder {folder}. It stays here because it still holds files that never sync: {names}. Delete them here if you no longer need them.", folder = &kept.folder, names = &names));
    }
    let mut warnings: Vec<Warning> = said
        .into_iter()
        .map(|message| Warning {
            message,
            resolve: None,
        })
        .collect();
    // Held back while Overleaf moves on, named once when the hold starts.
    warnings.extend(result.newly_unresolved_conflicts.iter().map(|file| {
        Warning {
        message: t!(
            "{file} still has conflict markers. Resolve them to bring in Overleaf's newer edits.",
            file = file
        ),
        resolve: Some(file.clone()),
    }
    }));
    warnings
}

/// Why a file stays here: the rule of Overleaf's that its name breaks.
fn name_warning(file: &str, problem: NameProblem) -> String {
    match problem {
        NameProblem::Backslash => t!(
            "Overleaf does not allow a backslash in file names, so {file} stays on this machine. Rename it to sync it.",
            file = file
        ),
        NameProblem::Asterisk => t!(
            "Overleaf does not allow an asterisk in file names, so {file} stays on this machine. Rename it to sync it.",
            file = file
        ),
        NameProblem::ControlCharacter => t!(
            "Overleaf does not allow control characters in file names, so {file} stays on this machine. Rename it to sync it.",
            file = file
        ),
        NameProblem::SupplementaryCharacter => t!(
            "Overleaf does not allow emoji or some rare characters in file names, so {file} stays on this machine. Rename it to sync it.",
            file = file
        ),
        NameProblem::DotsOrSpaces => t!(
            "Overleaf does not allow a name that is a dot, or starts or ends with a space, so {file} stays on this machine. Rename it to sync it.",
            file = file
        ),
        NameProblem::Reserved => t!(
            "Overleaf reserves the name {file} at the top of a project, so it stays on this machine. Rename it to sync it.",
            file = file
        ),
        NameProblem::TooLong => t!(
            "Overleaf does not allow names longer than 1024 characters, so {file} stays on this machine. Rename it to sync it.",
            file = file
        ),
    }
}

/// What a sync's conflicts with spots to resolve say (`marked`, read back
/// from disk by the caller); empty when there are none.
pub fn conflict_message(marked: &[&OverleafConflict]) -> String {
    if marked.is_empty() {
        return String::new();
    }
    let paths: Vec<&str> = marked.iter().map(|item| item.path.as_str()).collect();
    let files = summarize_paths(&paths);
    t!(
        "{files} changed in the same place here and on Overleaf. Choose what to keep at each marked spot in the editor; nothing uploads until then.",
        files = &files
    )
}

/// A binary file both sides changed: which copy the path kept (the newer
/// one), and the action that swaps in the one set aside.
pub fn binary_conflict(conflict: &OverleafConflict) -> (String, String) {
    let file = &conflict.path;
    if conflict.kept == Some(ConflictSide::ThisMac) {
        (
            t!(
                "{file} changed here and on Overleaf. Yours is newer, so it stays and goes up; Overleaf's is kept aside.",
                file = file
            ),
            t!("Use Overleaf's").to_string(),
        )
    } else {
        (
            t!(
                "{file} changed here and on Overleaf. Overleaf's is newer, so it replaced yours; yours is kept aside.",
                file = file
            ),
            t!("Use mine").to_string(),
        )
    }
}

/// Any files a sync brought in, merged, conflicted or deleted: the PDF and
/// the open editors follow them.
pub fn incoming(result: &OverleafSyncResult) -> bool {
    !result.pulled.is_empty()
        || !result.merged.is_empty()
        || !result.conflicts.is_empty()
        || !result.deleted_local.is_empty()
}

fn mentions_any(message: &str, phrases: &[&str]) -> bool {
    let lower = message.to_lowercase();
    phrases
        .iter()
        .any(|phrase| lower.contains(&phrase.to_lowercase()))
}

/// overleaf/api.rs's error for a request that never reached Overleaf, and
/// reqwest's own text for a body cut off mid-read.
pub fn is_transient_transport_failure(error: &str) -> bool {
    mentions_any(
        error,
        &["Could not reach Overleaf", "error decoding response body"],
    )
}

/// The backend's session-expired and not-connected errors, however a sync
/// step wraps them.
pub fn is_signed_out(error: &str) -> bool {
    mentions_any(
        error,
        &["Overleaf session expired", "Not connected to Overleaf"],
    )
}

/// A request Overleaf turned away while the session stayed valid
/// (`SESSION_STILL_VALID` in overleaf_rt.rs): often brief, but a lost share
/// persists.
pub fn is_project_refusal(error: &str) -> bool {
    mentions_any(error, &["session is still valid"])
}

/// How many refusals in a row are retried before one is reported.
pub const REFUSAL_RETRIES: u32 = 3;

/// Whether Overleaf asked us to slow down, in lattice-core's wordings for
/// the status ("Overleaf returned 429 Too Many Requests …", "… returned
/// HTTP 429 during upload"), so a path or a byte count that happens to hold
/// 429 is not mistaken for one.
pub fn is_rate_limited(error: &str) -> bool {
    error.contains("returned 429")
        || error.contains("HTTP 429")
        || error.to_lowercase().contains("too many requests")
}

/// How long a 429 asked to be left alone, when it said: lattice-core words a
/// rate-limited answer's `Retry-After` as "; retry after N s" (`expect_success`
/// and an upload's error, in seconds whichever form Overleaf sent it in).
pub fn retry_after(error: &str) -> Option<Duration> {
    let (_, rest) = error.rsplit_once("; retry after ")?;
    let (seconds, _) = rest.split_once(" s")?;
    seconds.parse().ok().map(Duration::from_secs)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn result() -> OverleafSyncResult {
        OverleafSyncResult::default()
    }

    #[test]
    fn the_summary_says_what_moved_or_why_nothing_did() {
        let mut synced = result();
        assert_eq!(summary(&synced), "Overleaf: already up to date.");
        synced.unresolved_conflicts = vec!["main.tex".into()];
        assert_eq!(
            summary(&synced),
            "Overleaf: waiting on conflict resolution in main.tex."
        );
        synced.pulled = vec!["a.tex".into()];
        assert_eq!(summary(&synced), "Overleaf: pulled 1, pushed 0.");
        synced.merged = vec!["b.tex".into()];
        assert_eq!(summary(&synced), "Overleaf: pulled 1, pushed 0, merged 1.");
    }

    /// Git sync through Overleaf's git bridge: a sync that stopped on a merge
    /// brought nothing in yet, so its line names what the merge left marked
    /// up, with what an earlier sync held, never "up to date".
    #[test]
    fn a_merge_that_stopped_names_its_conflicts_rather_than_up_to_date() {
        let mut synced = result();
        synced.merge_open = true;
        synced.conflicts = vec![OverleafConflict {
            path: "main.tex".into(),
            set_aside: String::new(),
            markers: true,
            kept: None,
        }];
        synced.unresolved_conflicts = vec!["main.tex".into(), "refs.bib".into()];
        assert_eq!(
            summary(&synced),
            "Overleaf: waiting on conflict resolution in main.tex, refs.bib."
        );
    }

    /// Git sync through Overleaf's git bridge sends commits only: what is
    /// left uncommitted looks synced unless it is named.
    #[test]
    fn work_a_git_sync_left_uncommitted_is_named_as_not_sent() {
        let mut synced = result();
        synced.uncommitted = vec!["main.tex".into(), "refs.bib".into()];
        let said = warnings(&synced);
        assert_eq!(said.len(), 1);
        assert_eq!(
            said[0].message,
            "Not sent to Overleaf, because they are not committed: main.tex, refs.bib. Commit them, then sync again."
        );
        assert_eq!(said[0].resolve, None);
    }

    #[test]
    fn each_thing_left_undone_is_one_warning_and_a_held_conflict_offers_the_resolver() {
        let mut synced = result();
        assert!(warnings(&synced).is_empty());
        synced.skipped_large = vec!["video.mp4".into()];
        synced.newly_unresolved_conflicts = vec!["main.tex".into()];
        let said = warnings(&synced);
        assert_eq!(said.len(), 2);
        assert!(said[0].message.contains("video.mp4") && said[0].resolve.is_none());
        assert_eq!(said[1].resolve.as_deref(), Some("main.tex"));
    }

    #[test]
    fn a_file_overleaf_refuses_by_name_is_named_with_the_rule_it_breaks() {
        let mut synced = result();
        synced.skipped_names = vec![lattice_core::overleaf::RejectedName {
            path: r"cvpr/\paperbib.bib".into(),
            problem: NameProblem::Backslash,
        }];
        let said = warnings(&synced);
        assert_eq!(said.len(), 1);
        assert_eq!(
            said[0].message,
            r"Overleaf does not allow a backslash in file names, so cvpr/\paperbib.bib stays on this machine. Rename it to sync it."
        );
    }

    #[test]
    fn failures_are_told_apart_by_the_backends_words() {
        assert!(is_transient_transport_failure(
            "Could not reach Overleaf: connection reset"
        ));
        assert!(is_signed_out(
            "Overleaf session expired. Reconnect in Settings → Overleaf."
        ));
        assert!(is_project_refusal(
            "Overleaf turned this request away, though the session is still valid."
        ));
        assert!(is_rate_limited("HTTP 429 Too Many Requests"));
        assert!(is_rate_limited(
            "Overleaf returned 429 Too Many Requests uploading main.tex."
        ));
        assert!(is_rate_limited(
            "Failed to upload \"a.txt\" to Overleaf: Overleaf returned HTTP 429 during upload"
        ));
        assert!(!is_rate_limited("Could not upload figures/fig-429.png"));
        assert_eq!(
            retry_after(
                "Failed to upload \"a.txt\" to Overleaf: Overleaf returned HTTP 429 during upload; retry after 45 s"
            ),
            Some(Duration::from_secs(45))
        );
        assert_eq!(
            retry_after(
                "Overleaf returned 429 Too Many Requests for the project download; retry after 120 s."
            ),
            Some(Duration::from_secs(120))
        );
        for told_nothing in [
            "Overleaf returned 429 Too Many Requests for the project download.",
            "Overleaf returned HTTP 429 during upload; retry after soon s",
            "Overleaf returned HTTP 429 during upload; retry after 45",
        ] {
            assert_eq!(retry_after(told_nothing), None, "{told_nothing}");
        }
        assert!(!is_signed_out("Could not reach Overleaf"));
    }

    #[test]
    fn long_file_lists_are_summarized_instead_of_listing_every_path() {
        let paths: Vec<String> = (1..=10)
            .map(|i| format!("figures/data/plot_{i}.csv"))
            .collect();
        assert_eq!(
            summarize_paths(&paths[..6]),
            "figures/data/plot_1.csv, figures/data/plot_2.csv, figures/data/plot_3.csv, figures/data/plot_4.csv, figures/data/plot_5.csv, figures/data/plot_6.csv"
        );
        assert_eq!(
            summarize_paths(&paths),
            "figures/data/plot_1.csv, figures/data/plot_2.csv, figures/data/plot_3.csv, figures/data/plot_4.csv, figures/data/plot_5.csv and 5 more files"
        );
    }

    #[test]
    fn actionable_warnings_keep_every_path_while_skipped_large_summarizes() {
        let paths: Vec<String> = (1..=8).map(|i| format!("ch_{i}.tex")).collect();
        let mut synced = result();
        synced.skipped_large = paths.clone();
        synced.refused_incoming = paths.clone();
        synced.uploaded_over_edits = paths.clone();
        let said = warnings(&synced);
        assert_eq!(said.len(), 3);
        assert!(said[0].message.contains("and 3 more files"));
        for path in &paths {
            assert!(said[1].message.contains(path));
            assert!(said[2].message.contains(path));
        }
        assert!(!said[1].message.contains("more files"));
        assert!(!said[2].message.contains("more files"));
    }
}
