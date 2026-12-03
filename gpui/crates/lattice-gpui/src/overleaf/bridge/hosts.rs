//! Which Overleaf server a link or session names, and opening a project
//! there.

use gpui::App;
use lattice_core::overleaf::OverleafLink;
use lattice_i18n::t;

use crate::notices;

/// Whether two Overleaf hosts are the same server (`overleafHostsMatch`).
pub fn hosts_match(left: &str, right: &str) -> bool {
    let canonical = |value: &str| {
        let trimmed = value.trim().trim_end_matches('/');
        if trimmed.is_empty() {
            return String::new();
        }
        let lower = trimmed.to_lowercase();
        let rest = lower
            .strip_prefix("https://")
            .map(|rest| ("https:", rest))
            .or_else(|| lower.strip_prefix("http://").map(|rest| ("http:", rest)))
            .unwrap_or(("https:", lower.as_str()));
        let host = rest.1.split(['/', '?', '#']).next().unwrap_or_default();
        format!("{}//{host}", rest.0)
    };
    canonical(left) == canonical(right)
}

/// A link with no host of its own uses the session's
/// (`overleafLinkMatchesSession`).
pub fn link_matches_session(session_host: &str, link_host: &str) -> bool {
    link_host.trim().is_empty() || hosts_match(session_host, link_host)
}

/// The project's page on Overleaf, in the browser.
pub fn open_on_overleaf(link: &OverleafLink, cx: &mut App) {
    let host = link.host.trim().trim_end_matches('/');
    if host.is_empty() {
        notices::error(
            t!("Could not open the project because its Overleaf host is invalid."),
            "",
            cx,
        );
        return;
    }
    let id: String = link
        .project_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    cx.open_url(&format!("{host}/project/{id}"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts_match_by_scheme_and_host_alone() {
        assert!(hosts_match("https://www.overleaf.com", "www.overleaf.com/"));
        assert!(hosts_match(
            "HTTPS://WWW.Overleaf.com/project",
            "https://www.overleaf.com"
        ));
        assert!(!hosts_match(
            "https://www.overleaf.com",
            "https://overleaf.example.edu"
        ));
        assert!(link_matches_session("https://www.overleaf.com", ""));
    }
}
