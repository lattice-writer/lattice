//! Which names in an entry's author list are repeats to remove.
use super::*;
use std::collections::BTreeSet;

/// Whether the entry names a work whose author list a source publishes.
pub(super) fn has_paper_identifier(values: &BTreeMap<String, String>) -> bool {
    project::bibliography_arxiv_id(values).is_some() || entry_doi(values).is_some()
}

/// The author expression without repeated names, or None when there is nothing
/// to change. Two authors of one paper can share a name (arXiv 2607.24653 lists
/// "Hao Wang" twice), so in an `identified` entry a person's name repeated
/// letter for letter stays. These are still repeats: the same name written
/// another way, an organisation named twice, any repeat in an entry without an
/// identifier, and a list in which every name repeats (one list fetched twice).
pub(super) fn deduplicated_authors(raw: &str, identified: bool) -> Option<String> {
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
    let mut people = Vec::new();
    for name in &names {
        if name.is_empty() {
            return None;
        }
        // Preserve the order of name parts: "Li Wang" and "Wang Li" may be
        // different people. Only explicit BibTeX commas authorize reordering.
        people.push(if !name.contains(['{', '}']) && name.matches(',').count() == 1 {
            let (family, given) = name.split_once(',').unwrap();
            normalize_text(&format!("{} {}", given.trim(), family.trim()))
        } else {
            normalize_text(name)
        });
    }
    let fetched_twice = people.iter().collect::<BTreeSet<_>>().len() > 1
        && people.iter().all(|person| people.iter().filter(|other| *other == person).count() > 1);
    let mut kept = Vec::new();
    for (index, (name, person)) in names.iter().zip(&people).enumerate() {
        // Unambiguous group suffixes in scholarly metadata are corporate
        // authors, not a person whose surname happens to be "Team".
        let corporate = !name.contains(['{', '}', ',', '\\'])
            && name.split_whitespace().count() > 1
            && name
                .split_whitespace()
                .last()
                .is_some_and(|last| matches!(last, "Team" | "Consortium" | "Collaboration"));
        let first = people.iter().position(|other| other == person).unwrap_or(index);
        let namesake = identified
            && !fetched_twice
            && !corporate
            && !name.starts_with('{')
            && crate::util::collapse_whitespace(name)
                == crate::util::collapse_whitespace(names[first]);
        if first == index || namesake {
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
            assert_eq!(deduplicated_authors(raw, false).as_deref(), Some(expected));
        }
        for value in [
            "{Li Wang and Wang Li}",
            "{Alice Smith and Adam Smith}",
            "{A. Smith and Alice Smith}",
            "authors # { and Bob Jones}",
            "{Alice Smith} # { and Alice Smith}",
            "{Alice Smith and}",
        ] {
            assert!(deduplicated_authors(value, false).is_none(), "{value}");
        }
    }

    #[test]
    fn namesakes_in_an_identified_paper_are_both_kept() {
        let entry = |authors: &str| {
            format!("@misc{{k,title={{Kimi}},author={{{authors}}},eprint={{2607.24653}},year={{2026}}}}")
        };
        let once = entry("Hao Wang and Bob Jones");
        let both = entry("Hao Wang and Hao Wang and Bob Jones");
        assert_eq!(protect_bibtex(&both), both);
        for repeated in [
            "Hao Wang and Bob Jones and Wang, Hao",
            "Hao Wang and Bob Jones and Hao Wang and Bob Jones",
        ] {
            let cleaned = protect_bibtex(&entry(repeated));
            assert_eq!(fields(&cleaned)["author"], "Hao Wang and Bob Jones", "{repeated}");
        }
        assert_eq!(
            deduplicated_authors("{Kimi Team and Kimi Team}", true).as_deref(),
            Some("{{Kimi Team}}")
        );
        assert_eq!(
            deduplicated_authors("{Hao Wang and Hao Wang}", false).as_deref(),
            Some("{Hao Wang}")
        );
        // An entry that lists the name once is still the same paper, and a
        // check offers the second author back.
        assert!(metadata_identity_matches(&both, &both));
        assert!(metadata_identity_matches(&once, &both));
        assert!(!metadata_identity_matches(&both, &once));
        let after = compare_title_entry(&once, &both).after.unwrap();
        assert_eq!(fields(&after)["author"], "Hao Wang and Hao Wang and Bob Jones");
    }
}
