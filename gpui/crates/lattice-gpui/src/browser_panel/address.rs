//! What the Browser panel's address field opens (`gpui/docs/browser.md`,
//! "The panel"): text that reads as a web address loads as typed, with or
//! without its scheme, and anything else is searched for with Google, as a
//! browser's address bar does.

use url::{Host, Url};

/// Google's results page; the typed words are its `q`.
const SEARCH: &str = "https://www.google.com/search";

/// The `http` or `https` address the field opens for `typed`: the address
/// itself when the text reads as one ([`web_address`]), else a search for
/// it. `None` for blank text.
pub(super) fn address_for(typed: &str) -> Option<String> {
    let typed = typed.trim();
    if typed.is_empty() {
        return None;
    }
    web_address(typed).or_else(|| search_for(typed))
}

/// `typed` as a web address, when it reads as one: a whole `http` or
/// `https` address, or a host with an optional port and path after it. The
/// host is a domain whose last label is a top-level domain, `localhost`, or
/// an IP address written out in full. Without a scheme, a host on this
/// computer or its network opens over `http`, as a development server
/// rarely has a certificate, and any other over `https`.
fn web_address(typed: &str) -> Option<String> {
    if typed.chars().any(char::is_whitespace) {
        return None;
    }
    let lower = typed.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        let url = Url::parse(typed).ok().filter(|url| url.host().is_some())?;
        return Some(url.into());
    }
    // Another app's or another protocol's address (`file://`, `mailto:`),
    // or a name before an `@`, is searched for, never loaded: prefixed with
    // `http://`, `mailto:editor@example.org` would read as a sign-in to
    // example.org.
    let host = typed.split(['/', '?', '#']).next().unwrap_or_default();
    if typed.contains("://") || host.contains('@') {
        return None;
    }
    let mut url = Url::parse(&format!("http://{typed}")).ok()?;
    let local = match url.host()? {
        // The URL standard reads `1.5` and a DOI's `10.5281` as IPv4
        // addresses (1.0.0.5); only four numbers typed out are one here.
        Host::Ipv4(_) => {
            let name = host.rsplit_once(':').map_or(host, |(name, _)| name);
            if name.split('.').count() != 4 {
                return None;
            }
            true
        }
        Host::Ipv6(_) => true,
        Host::Domain(domain) if domain == "localhost" || domain.ends_with(".localhost") => true,
        Host::Domain(domain) if has_top_level_domain(domain) => false,
        Host::Domain(_) => return None,
    };
    if !local {
        url.set_scheme("https").ok()?;
    }
    Some(url.into())
}

/// Whether `domain`, as the URL parser gives it (lower case, international
/// labels in punycode), ends in a top-level domain after at least one other
/// label: two letters or more, or an international one (`xn--`). An
/// abbreviation (`e.g.`) or a version (`v2.0`) does not.
fn has_top_level_domain(domain: &str) -> bool {
    let domain = domain.strip_suffix('.').unwrap_or(domain);
    let Some((rest, top)) = domain.rsplit_once('.') else {
        return false;
    };
    let top_level =
        top.starts_with("xn--") || (top.len() >= 2 && top.chars().all(|c| c.is_ascii_alphabetic()));
    top_level && !rest.split('.').any(str::is_empty)
}

/// Google's results page for `words`.
fn search_for(words: &str) -> Option<String> {
    Url::parse_with_params(SEARCH, &[("q", words)])
        .ok()
        .map(String::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The ask: the Browser panel's bar opens an address typed in it, with or
    /// without its scheme, and searches for anything else, so the panel is
    /// of use before any link opened a page in it.
    #[test]
    fn a_typed_address_opens_and_other_text_is_searched_for() {
        assert_eq!(
            address_for("https://arxiv.org/abs/1706.03762").as_deref(),
            Some("https://arxiv.org/abs/1706.03762")
        );
        assert_eq!(
            address_for("arxiv.org/abs/1706.03762").as_deref(),
            Some("https://arxiv.org/abs/1706.03762")
        );
        assert_eq!(
            address_for("  www.overleaf.com  ").as_deref(),
            Some("https://www.overleaf.com/")
        );
        assert_eq!(
            address_for("localhost:5173").as_deref(),
            Some("http://localhost:5173/")
        );
        assert_eq!(
            address_for("127.0.0.1:8080/typed").as_deref(),
            Some("http://127.0.0.1:8080/typed")
        );
        assert_eq!(
            address_for("attention is all you need").as_deref(),
            Some("https://www.google.com/search?q=attention+is+all+you+need")
        );
        assert_eq!(
            address_for("什么是 LaTeX").as_deref(),
            Some("https://www.google.com/search?q=%E4%BB%80%E4%B9%88%E6%98%AF+LaTeX")
        );
        assert_eq!(address_for("   "), None);
    }

    /// A DOI, an arXiv identifier, a version and an abbreviation read as
    /// numbers or words, not as hosts: the URL standard alone would load
    /// `10.5281/zenodo.1234` from the IPv4 address 10.0.20.161.
    #[test]
    fn identifiers_and_abbreviations_are_searched_for() {
        assert_eq!(
            address_for("10.5281/zenodo.1234").as_deref(),
            Some("https://www.google.com/search?q=10.5281%2Fzenodo.1234")
        );
        assert_eq!(
            address_for("1706.03762").as_deref(),
            Some("https://www.google.com/search?q=1706.03762")
        );
        assert_eq!(
            address_for("v2.0").as_deref(),
            Some("https://www.google.com/search?q=v2.0")
        );
        assert_eq!(
            address_for("e.g.").as_deref(),
            Some("https://www.google.com/search?q=e.g.")
        );
    }

    /// The panel's rule (`gpui/docs/browser.md`, Outside pages): only `http`
    /// and `https` load, so another scheme typed in the bar is searched for,
    /// and an address with a name before an `@` never signs in anywhere.
    #[test]
    fn another_scheme_typed_in_the_bar_is_searched_for() {
        assert_eq!(
            address_for("file:///etc/hosts").as_deref(),
            Some("https://www.google.com/search?q=file%3A%2F%2F%2Fetc%2Fhosts")
        );
        assert_eq!(
            address_for("mailto:editor@example.org").as_deref(),
            Some("https://www.google.com/search?q=mailto%3Aeditor%40example.org")
        );
        assert_eq!(
            address_for("javascript:alert(1)").as_deref(),
            Some("https://www.google.com/search?q=javascript%3Aalert%281%29")
        );
    }
}
