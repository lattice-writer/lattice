//! Which names in an entry's author list are repeats to remove.
use super::*;

pub(super) fn deduplicated_authors(raw: &str) -> Option<String> {
    let body = raw
        .strip_prefix('{')
        .and_then(|v| v.strip_suffix('}'))
        .or_else(|| raw.strip_prefix('"').and_then(|v| v.strip_suffix('"')))?;
    let mut names = Vec::new();
    let (mut depth, mut start) = (0, 0);
    for (index, character, after) in brace_depths(body) {
        depth = after;
        if depth < 0 || (depth == 0 && character == '#') {
            return None;
        }
        if depth == 0
            && body.get(index..index + 3).is_some_and(|word| word.eq_ignore_ascii_case("and"))
            && body[..index].chars().next_back().is_some_and(char::is_whitespace)
            && body[index + 3..].chars().next().is_some_and(char::is_whitespace)
        {
            names.push(body[start..index].trim());
            start = index + 3;
        }
    }
    if depth != 0 {
        return None;
    }
    names.push(body[start..].trim());
    let mut seen = Vec::new();
    let mut kept = Vec::new();
    for name in &names {
        if name.is_empty() {
            return None;
        }
        // Preserve the order of name parts: "Li Wang" and "Wang Li" may be
        // different people. Only explicit BibTeX commas authorize reordering.
        let normalized = if !name.contains(['{', '}']) && name.matches(',').count() == 1 {
            let (family, given) = name.split_once(',').unwrap();
            normalize_text(&format!("{} {}", given.trim(), family.trim()))
        } else {
            normalize_text(name)
        };
        if !seen.contains(&normalized) {
            seen.push(normalized);
            // Unambiguous group suffixes in scholarly metadata are corporate
            // authors, not a person whose surname happens to be "Team".
            let corporate = !name.contains(['{', '}', ',', '\\'])
                && name.split_whitespace().count() > 1
                && name
                    .split_whitespace()
                    .last()
                    .is_some_and(|last| matches!(last, "Team" | "Consortium" | "Collaboration"));
            kept.push(if corporate { format!("{{{name}}}") } else { (*name).to_string() });
        }
    }
    (kept != names).then(|| format!("{{{}}}", kept.join(" and ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn author_cleanup_preserves_names_order_groups_and_expressions() {
        for (raw, expected) in [
            ("{Smith, Alice and Bob Jones AND Alice Smith}", "{Smith, Alice and Bob Jones}"),
            (
                "{{Research and Development} and Smith, Alice and {Research and Development}}",
                "{{Research and Development} and Smith, Alice}",
            ),
        ] {
            assert_eq!(deduplicated_authors(raw).as_deref(), Some(expected));
        }
        for value in [
            "{Li Wang and Wang Li}",
            "{Alice Smith and Adam Smith}",
            "{A. Smith and Alice Smith}",
            "authors # { and Bob Jones}",
            "{Alice Smith} # { and Alice Smith}",
            "{Alice Smith and}",
        ] {
            assert!(deduplicated_authors(value).is_none(), "{value}");
        }
    }
}
