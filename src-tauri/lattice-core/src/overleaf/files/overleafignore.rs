//! `.overleafignore`: the writer's own list of what stays out of Overleaf
//! sync, in `.gitignore`'s syntax, at the project root (LATA-170).
//!
//! Not `.gitignore` itself: people gitignore generated figures that
//! Overleaf needs to compile, and Overleaf's own imports carry generic ones,
//! so honouring it would quietly stop files the paper needs from syncing.
//!
//! A path the rules match takes no part in sync on either side: it is left
//! out of this copy's files, out of Overleaf's, and out of the agreed table,
//! all three by the same rules (`excluded_in`). That is what makes adding a
//! pattern safe. Were only this copy's side filtered, a file still on
//! Overleaf would read as "deleted here" and the writer's "When you delete
//! a file here" setting could remove it there; were only Overleaf's, the
//! file here would read as "deleted on Overleaf" and be deleted here. So an
//! excluded file stays exactly as it is on both sides, and its edits stop
//! travelling. Removing the pattern brings it back as a file both sides
//! have, merged against the last agreed copy.
//!
//! The file itself never syncs (`is_excluded`), like `.gitignore`: it is
//! this writer's choice, not something to hand a co-author.
//!
//! Matching ignores letter case, as the disk here does. A file's own
//! pattern wins over a folder's above it, so `!/notes/keep.tex` brings one
//! file inside an excluded `/notes/` back (git itself would not).

use super::{sha256_hex, validate_inventory_path, write_local_file};
use ignore::gitignore::{Gitignore, GitignoreBuilder};
use std::fs;
use std::path::Path;

/// Its name, at the project root.
pub const IGNORE_FILE: &str = ".overleafignore";

/// A project's `.overleafignore`, read again by every sync, preview and
/// check, so an edit to the file (by hand, by the agent, by the tree's menu)
/// holds from the next sync on.
#[derive(Clone, Default)]
pub struct OverleafIgnore {
    rules: Option<Gitignore>,
    /// The file's hash, when there is one (see [`Self::fingerprint`]).
    fingerprint: Option<String>,
}

impl std::fmt::Debug for OverleafIgnore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("OverleafIgnore").field(&self.fingerprint).finish()
    }
}

impl PartialEq for OverleafIgnore {
    fn eq(&self, other: &Self) -> bool {
        self.fingerprint == other.fingerprint
    }
}

impl OverleafIgnore {
    /// The rules `root` holds; none when it has no `.overleafignore`.
    pub fn of(root: &Path) -> Self {
        fs::read(root.join(IGNORE_FILE)).map(|bytes| Self::parse(&bytes)).unwrap_or_default()
    }

    /// The rules in a `.overleafignore`'s bytes. A line that is not a valid
    /// pattern is skipped, as git skips one: the rest still hold.
    pub fn parse(bytes: &[u8]) -> Self {
        let text = String::from_utf8_lossy(bytes);
        let mut builder = GitignoreBuilder::new("");
        builder.case_insensitive(true).ok();
        for line in text.lines() {
            if let Err(error) = builder.add_line(None, line) {
                log::warn!("{IGNORE_FILE}: skipped a line: {error}");
            }
        }
        let rules = builder.build().ok().filter(|rules| !rules.is_empty());
        Self { rules, fingerprint: Some(sha256_hex(bytes)) }
    }

    /// Whether the file at `path` (forward-slash, relative to the project)
    /// stays out of sync, by its own name or a folder's above it.
    pub fn is_ignored(&self, path: &str) -> bool {
        self.matches(path, false)
    }

    /// [`Self::is_ignored`] for a folder (`folder`) or a file.
    pub fn matches(&self, path: &str, folder: bool) -> bool {
        let Some(rules) = &self.rules else {
            return false;
        };
        !path.is_empty() && rules.matched_path_or_any_parents(path, folder).is_ignore()
    }

    /// Identifies the rules: the file's hash, `None` without one. A sync
    /// records it (`SyncState::ignore_rules`); while it differs, the agreed
    /// table cannot stand in for Overleaf's copy, since a path the old rules
    /// left out may be on Overleaf in a version this copy never saw.
    pub fn fingerprint(&self) -> Option<&str> {
        self.fingerprint.as_deref()
    }
}

/// `path` as a pattern that names exactly it from the project root:
/// `/figures/plot.pdf`, or `/notes/` for a folder, with the characters a
/// pattern gives meaning to escaped.
fn pattern(path: &str, folder: bool) -> String {
    let mut line = String::from("/");
    for ch in path.chars() {
        if matches!(ch, '*' | '?' | '[' | ']' | '{' | '}' | '\\' | '!' | '#') {
            line.push('\\');
        }
        line.push(ch);
    }
    // A trailing space is dropped from a pattern unless escaped.
    if line.ends_with(' ') {
        line.pop();
        line.push_str("\\ ");
    }
    if folder {
        line.push('/');
    }
    line
}

/// Whether `line` is the pattern the tree's menu writes for `path`, either
/// way (left out, or brought back with `!`), which it may take out again.
fn names_exactly(line: &str, path: &str, folder: bool) -> bool {
    let line = line.trim_end();
    let own = pattern(path, folder);
    line == own || line.strip_prefix('!') == Some(own.as_str())
}

fn read_lines(root: &Path) -> Result<Vec<String>, String> {
    match fs::read(root.join(IGNORE_FILE)) {
        Ok(bytes) => Ok(String::from_utf8_lossy(&bytes).lines().map(str::to_string).collect()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(format!("Could not read {IGNORE_FILE}: {error}")),
    }
}

fn write_lines(root: &Path, lines: &[String]) -> Result<(), String> {
    let mut text = lines.join("\n");
    if !text.is_empty() {
        text.push('\n');
    }
    write_local_file(root, IGNORE_FILE, text.as_bytes())
}

fn rules_of(lines: &[String]) -> OverleafIgnore {
    OverleafIgnore::parse(lines.join("\n").as_bytes())
}

/// Keep `path` (a file, or with `folder` a folder and everything in it) out
/// of Overleaf sync from the next sync on: the tree's Don't sync to
/// Overleaf. A pattern that brought it back is taken out first; nothing is
/// added when the rules already leave it out. Nothing is deleted on either
/// side: Overleaf keeps its copy until the writer removes it there
/// ([`remove_ignored`](crate::overleaf::remove_ignored)).
pub fn exclude_from_overleaf(root: &Path, path: &str, folder: bool) -> Result<(), String> {
    validate_inventory_path(path)?;
    let mut lines = read_lines(root)?;
    lines.retain(|line| !(line.starts_with('!') && names_exactly(line, path, folder)));
    if !rules_of(&lines).matches(path, folder) {
        lines.push(pattern(path, folder));
    }
    write_lines(root, &lines)
}

/// Sync `path` with Overleaf again: the tree's Sync to Overleaf again. Its
/// own pattern is taken out; when a broader one still leaves it out (`*.pdf`,
/// a folder above it), a `!` pattern brings it back. It then rejoins sync as
/// a file both sides may have, merged against the last agreed copy.
pub fn include_in_overleaf(root: &Path, path: &str, folder: bool) -> Result<(), String> {
    validate_inventory_path(path)?;
    let mut lines = read_lines(root)?;
    lines.retain(|line| line.starts_with('!') || !names_exactly(line, path, folder));
    if rules_of(&lines).matches(path, folder) {
        lines.push(format!("!{}", pattern(path, folder)));
    }
    write_lines(root, &lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules(text: &str) -> OverleafIgnore {
        OverleafIgnore::parse(text.as_bytes())
    }

    #[test]
    fn rules_follow_gitignore_syntax() {
        let ignore = rules("# notes\n/TIP版本精修/\n*.csv\ndrafts/old.tex\n!keep.csv\n");
        for (path, ignored) in [
            ("TIP版本精修/notes.tex", true),
            ("TIP版本精修/deep/fig.png", true),
            ("chapters/TIP版本精修/notes.tex", false),
            ("data/run.csv", true),
            ("data/keep.csv", false),
            ("drafts/old.tex", true),
            ("chapters/drafts/old.tex", false),
            ("main.tex", false),
            // Letter case is the disk's: ignored.
            ("DATA/RUN.CSV", true),
            ("tip版本精修/notes.tex", true),
        ] {
            assert_eq!(ignore.is_ignored(path), ignored, "{path}");
        }
        assert!(ignore.matches("TIP版本精修", true));
        assert!(!ignore.matches("TIP版本精修", false), "a folder pattern names folders only");
    }

    #[test]
    fn no_file_and_a_blank_file_leave_everything_in() {
        let dir = crate::test_support::TempDir::new("overleafignore-none");
        let none = OverleafIgnore::of(&dir);
        assert!(!none.is_ignored("main.tex"));
        assert_eq!(none.fingerprint(), None);
        dir.write(IGNORE_FILE, "\n# only a comment\n");
        let blank = OverleafIgnore::of(&dir);
        assert!(!blank.is_ignored("main.tex"));
        assert!(blank.fingerprint().is_some(), "any file is a set of rules a sync records");
        assert_ne!(none, blank);
    }

    #[test]
    fn a_bad_line_is_skipped_and_the_rest_still_hold() {
        let ignore = rules("figures/[z-a].png\nnotes/\n");
        assert!(ignore.is_ignored("notes/a.tex"));
    }

    #[test]
    fn the_menu_writes_a_pattern_naming_exactly_the_path_and_takes_it_back_out() {
        let dir = crate::test_support::TempDir::new("overleafignore-menu");
        dir.write(IGNORE_FILE, "# mine\n*.csv\n");
        exclude_from_overleaf(&dir, "TIP版本精修", true).unwrap();
        exclude_from_overleaf(&dir, "figures/plot [v2]*.pdf", false).unwrap();
        // Already out: nothing more written.
        exclude_from_overleaf(&dir, "data/run.csv", false).unwrap();
        exclude_from_overleaf(&dir, "TIP版本精修", true).unwrap();
        let text = fs::read_to_string(dir.join(IGNORE_FILE)).unwrap();
        assert_eq!(text, "# mine\n*.csv\n/TIP版本精修/\n/figures/plot \\[v2\\]\\*.pdf\n");
        let ignore = OverleafIgnore::of(&dir);
        assert!(ignore.is_ignored("TIP版本精修/a.tex"));
        assert!(ignore.is_ignored("figures/plot [v2]*.pdf"));
        assert!(!ignore.is_ignored("figures/plot v.pdf"), "escaped, not a glob");

        include_in_overleaf(&dir, "TIP版本精修", true).unwrap();
        include_in_overleaf(&dir, "figures/plot [v2]*.pdf", false).unwrap();
        assert_eq!(fs::read_to_string(dir.join(IGNORE_FILE)).unwrap(), "# mine\n*.csv\n");

        // Left out by a broader pattern: brought back with `!`, and leaving
        // it out again takes that back out.
        include_in_overleaf(&dir, "data/keep.csv", false).unwrap();
        assert!(!OverleafIgnore::of(&dir).is_ignored("data/keep.csv"));
        assert!(OverleafIgnore::of(&dir).is_ignored("data/run.csv"));
        exclude_from_overleaf(&dir, "data/keep.csv", false).unwrap();
        assert_eq!(fs::read_to_string(dir.join(IGNORE_FILE)).unwrap(), "# mine\n*.csv\n");

        // A file inside an excluded folder comes back on its own.
        exclude_from_overleaf(&dir, "notes", true).unwrap();
        include_in_overleaf(&dir, "notes/keep.tex", false).unwrap();
        let ignore = OverleafIgnore::of(&dir);
        assert!(!ignore.is_ignored("notes/keep.tex"));
        assert!(ignore.is_ignored("notes/other.tex"));

        // Braces are literal in a name, not alternatives.
        exclude_from_overleaf(&dir, "fig{1}.tex", false).unwrap();
        exclude_from_overleaf(&dir, "fig{1}.tex", false).unwrap();
        exclude_from_overleaf(&dir, "a{b,c}.tex", false).unwrap();
        let ignore = OverleafIgnore::of(&dir);
        assert!(ignore.is_ignored("fig{1}.tex") && !ignore.is_ignored("fig1.tex"));
        assert!(ignore.is_ignored("a{b,c}.tex") && !ignore.is_ignored("ab.tex"));
        let text = fs::read_to_string(dir.join(IGNORE_FILE)).unwrap();
        assert_eq!(text.matches("/fig\\{1\\}.tex").count(), 1, "{text}");
    }

    #[test]
    fn a_path_outside_the_project_is_refused() {
        let dir = crate::test_support::TempDir::new("overleafignore-unsafe");
        assert!(exclude_from_overleaf(&dir, "../elsewhere", true).is_err());
        assert!(!dir.join(IGNORE_FILE).exists());
    }
}
