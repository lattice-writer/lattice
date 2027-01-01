//! Writing one accepted replacement. The entry must still match the preview
//! it was computed from and still describe the same paper; the write goes
//! through the project's checked citation transaction.
use super::*;

pub fn apply(root: &Path, path: &str, key: &str, before: &str, after: &str) -> Result<(), String> {
    crate::bib_turn_guard::settle(root, Some(path))?;
    let sources = audit_sources(root)?;
    let whole = registered_source(&sources, path)?;
    let (start, end) = entry_span(whole, key)?.ok_or("The bibliography entry no longer exists.")?;
    if &whole[start..end] != before {
        return Err("The bibliography entry changed after the preview. Scan it again.".into());
    }
    if single_entry_key(after).as_deref() != Some(key) {
        return Err(
            "The proposed replacement must be exactly one entry with the same citation key.".into(),
        );
    }
    // Evidence independent of the title: a DOI that another entry already
    // claims means this proposal duplicates that paper rather than correcting
    // this one, which is the shape a wrong publication match takes.
    if let Some(conflict) = doi_owned_by_another_entry(&sources, path, key, after) {
        return Err(format!(
            "That update would give this entry the DOI already used by '{conflict}', \
             so it describes a different paper. Check the record before applying it."
        ));
    }
    if !metadata_identity_matches(before, after) && !is_safe_local_cleanup(before, after) {
        return Err("The proposed metadata conflicts with this reference's identity. Check the title, authors, identifiers, year, and venue manually.".into());
    }
    // The accepted entry is written as the writer's setting lays it out; the
    // checks above judged the proposal, not its layout.
    crate::papers::remember_rewrite(root, before, after, &[key]);
    let laid_out = crate::citation_format::format_written(after, &[key]);
    let after = laid_out.as_str();
    let mut next = whole.to_string();
    next.replace_range(start..end, after);
    // Audit writes bypass editor autosave formatting. Normalize only the gaps
    // beside the replaced entry: the writer's spacing between every other
    // entry in the file stays as written. Reverse traversal keeps the
    // original byte offsets valid after each edit.
    let replaced = start..start + after.len();
    let separator = if whole.contains("\r\n") { "\r\n\r\n" } else { "\n\n" };
    let entries = project::bibliography_entry_spans(&next);
    for pair in entries.windows(2).rev() {
        let (_, left_start, left_end) = &pair[0];
        let (_, right_start, right_end) = &pair[1];
        let beside = *left_start == replaced.start || *right_start == replaced.start;
        if beside
            && complete_entry(&next[*left_start..*left_end])
            && complete_entry(&next[*right_start..*right_end])
            && next[*left_end..*right_start]
                .bytes()
                .all(|b| matches!(b, b' ' | b'\t' | b'\r' | b'\n'))
        {
            next.replace_range(*left_end..*right_start, separator);
        }
    }
    project::apply_citation_transaction_checked(
        root,
        "Audit bibliography entry",
        vec![(path.to_string(), whole.to_string(), next)],
    )?;
    Ok(())
}

/// The project's own bibliography and the text of its entry `key`, for a row
/// to compare a page against.
pub fn primary_entry(root: &Path, key: &str) -> Result<Option<(String, String)>, String> {
    let path = crate::project::read_manifest(root)?.primary_bibliography;
    if path.is_empty() {
        return Ok(None);
    }
    Ok(registered_entry(root, &path, key)?.map(|entry| (path, entry)))
}

/// Write the values the writer picked from a page into the entry, which must
/// still read `before`. Unlike [`apply`] this is their own choice, so a new
/// title or a distant year is theirs to make, and `after` is written as it is:
/// not laid out again, so no other byte of the file changes and writing
/// `before` back restores it.
pub fn choose(root: &Path, path: &str, key: &str, before: &str, after: &str) -> Result<(), String> {
    crate::bib_turn_guard::settle(root, Some(path))?;
    let sources = audit_sources(root)?;
    let whole = registered_source(&sources, path)?;
    let (start, end) = entry_span(whole, key)?.ok_or("The bibliography entry no longer exists.")?;
    if &whole[start..end] != before {
        return Err("The bibliography entry changed after the preview. Scan it again.".into());
    }
    if single_entry_key(after).as_deref() != Some(key) {
        return Err(
            "The proposed replacement must be exactly one entry with the same citation key.".into(),
        );
    }
    let doi = |entry: &str| fields(entry).get("doi").and_then(|value| normalize_doi(value));
    if doi(before) != doi(after) {
        if let Some(conflict) = doi_owned_by_another_entry(&sources, path, key, after) {
            return Err(format!(
                "That update would give this entry the DOI already used by '{conflict}', \
                 so it describes a different paper. Check the record before applying it."
            ));
        }
    }
    crate::papers::remember_rewrite(root, before, after, &[key]);
    let mut next = whole.to_string();
    next.replace_range(start..end, after);
    project::apply_citation_transaction_checked(
        root,
        "Update bibliography entry",
        vec![(path.to_string(), whole.to_string(), next)],
    )?;
    Ok(())
}

/// The key of a different entry that already carries `after`'s DOI, if any.
fn doi_owned_by_another_entry(
    sources: &[(String, String)], path: &str, key: &str, after: &str,
) -> Option<String> {
    let doi = fields(after).get("doi").and_then(|v| normalize_doi(v))?;
    sources.iter().find_map(|(other_path, source)| {
        project::bibliography_entry_spans(source)
            .into_iter()
            .find(|(other_key, start, end)| {
                !(other_path == path && other_key == key)
                    && fields(&source[*start..*end])
                        .get("doi")
                        .and_then(|v| normalize_doi(v))
                        .is_some_and(|v| v == doi)
            })
            .map(|(other_key, _, _)| other_key)
    })
}

/// The entry's current text in a registered bibliography, if it still exists.
pub(super) fn registered_entry(
    root: &Path, path: &str, key: &str,
) -> Result<Option<String>, String> {
    let sources = audit_sources(root)?;
    let source = registered_source(&sources, path)?;
    Ok(entry_span(source, key)?.map(|(start, end)| source[start..end].to_string()))
}

pub(super) fn registered_source<'a>(
    sources: &'a [(String, String)], path: &str,
) -> Result<&'a str, String> {
    let source = sources
        .iter()
        .find(|(registered, _)| registered == path)
        .map(|(_, source)| source.as_str())
        .ok_or_else(|| "That bibliography is not registered in this project.".to_string())?;
    if has_conflict_markers(source) {
        return Err(UNRESOLVED_CONFLICT.into());
    }
    Ok(source)
}

/// Duplicate keys make the target ambiguous, so they are an error, not a guess.
pub(super) fn entry_span(source: &str, key: &str) -> Result<Option<(usize, usize)>, String> {
    let mut matches =
        project::bibliography_entry_spans(source).into_iter().filter(|(k, _, _)| k == key);
    let first = matches.next();
    if matches.next().is_some() {
        return Err(
            "Duplicate citation key in this file; fix it before checking or applying updates."
                .into(),
        );
    }
    Ok(first.map(|(_, start, end)| (start, end)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_overleaf_conflicted_bibliography_is_reported_once_instead_of_as_duplicates() {
        // The shape Overleaf sync left behind when it could not merge
        // references.bib: diff3 markers around the whole file, plus the
        // untouched local copy saved beside it.
        let project = TestProject::new();
        let root = &project.root;
        let entry =
            "@misc{doe2020,\n  title = {A Study},\n  author = {Doe, Jane},\n  year = {2020},\n}";
        let other = "@misc{roe2021,\n  title = {Another Study},\n  author = {Roe, Rick},\n  year = {2021},\n}";
        let local = format!("{entry}\n\n{other}\n");
        let conflicted = format!(
            "<<<<<<< ours\n{entry}\n\n{other}\n||||||| original\n{entry}\n=======\n>>>>>>> theirs\n"
        );
        project.write_bib(&conflicted);
        fs::write(root.join("references (local conflict 20260926-1808).bib"), &local).unwrap();

        let conflicted_scan = scan(root).unwrap();
        assert!(conflicted_scan.entries.is_empty(), "{:?}", conflicted_scan.entries);
        assert_eq!(conflicted_scan.issues.len(), 1, "{:?}", conflicted_scan.issues);
        assert_eq!(conflicted_scan.issues[0].path, "references.bib");
        assert_eq!(conflicted_scan.issues[0].message, UNRESOLVED_CONFLICT);

        // A check or update started before the sync wrote the markers must
        // stop with the same explanation, not a duplicate-key error.
        assert_eq!(
            registered_entry(root, "references.bib", "doe2020").unwrap_err(),
            UNRESOLVED_CONFLICT
        );
        assert_eq!(
            apply(root, "references.bib", "doe2020", entry, entry).unwrap_err(),
            UNRESOLVED_CONFLICT
        );
        assert_eq!(project.read_bib(), conflicted);

        // Once resolved, the backup copy is still not treated as a source.
        project.write_bib(&local);
        let resolved_scan = scan(root).unwrap();
        assert_eq!(resolved_scan.entries.len(), 2);
        assert!(resolved_scan.issues.is_empty(), "{:?}", resolved_scan.issues);
    }

    #[test]
    fn sequential_apply_normalizes_entry_gaps_without_invalidating_previews() {
        for newline in ["\n", "\r\n"] {
            for gap in ["", " ", newline, &newline.repeat(4)] {
                let one = "@article{one,title={One},author={Alice},year={2024}}";
                let two = "@book{two,title={Two},author={Bob},year={2023}}";
                let three = "@misc{three,title={Three},note={Keep {NASA}}}";
                let tail = format!("{newline}% Keep this comment{newline}@string{{J = \"Journal\"}}{newline}@misc{{draft,title={{unfinished");
                let project = TestProject::with_bib(&format!("{one}{gap}{two}{gap}{three}{tail}"));
                let after_one = one.replace("year={2024}", "year={2024},pages={1--9}");
                let after_two = two.replace("year={2023}", "year={2023},publisher={Press}");
                apply(&project.root, "references.bib", "one", one, &after_one).unwrap();
                // Bulk apply reuses the original previews. Formatting must not
                // change the next entry's bytes and cause a snapshot conflict.
                apply(&project.root, "references.bib", "two", two, &after_two).unwrap();
                assert_eq!(
                    project.read_bib(),
                    format!(
                        "{after_one}{newline}{newline}{after_two}{newline}{newline}{three}{tail}"
                    ),
                    "gap={gap:?} newline={newline:?}"
                );
            }
        }
    }

    #[test]
    fn apply_leaves_the_writers_spacing_between_other_entries() {
        // LATT-610: an Apply used to collapse every blank gap in the file.
        let one = "@article{one,title={One},author={Alice},year={2024}}";
        let two = "@book{two,title={Two},author={Bob},year={2023}}";
        let three = "@misc{three,title={Three},author={Cy},year={2022}}";
        let project = TestProject::with_bib(&format!("{one}\n\n\n\n{two}\n{three}\n"));
        let after_one = one.replace("year={2024}", "year={2024},pages={1--9}");
        apply(&project.root, "references.bib", "one", one, &after_one).unwrap();
        assert_eq!(project.read_bib(), format!("{after_one}\n\n{two}\n{three}\n"));
    }

    #[test]
    fn apply_is_snapshot_checked_and_preserves_other_entries() {
        let before = "@article{one, title={Old}, author={A}, year={2020}}";
        let other = "@article{two, title={Other}, author={B}, year={2021}}";
        let project = TestProject::with_bib(&format!("{before}\n\n{other}\n"));
        let (root, path) = (&project.root, "references.bib");
        let after = "@article{one, title={Old}, author={A}, year={2020}, pages={1--9}}";
        let different = after.replace("title={Old}", "title={Different paper}");
        assert!(apply(root, path, "one", before, &different).is_err());
        apply(root, path, "one", before, after).unwrap();
        let contents = project.read_bib();
        assert!(contents.contains(after));
        assert!(contents.contains(other));
        assert!(apply(root, path, "one", before, after).unwrap_err().contains("changed"));
        assert!(root.join(".research/history").is_dir());
    }

    #[test]
    fn apply_rejects_a_doi_already_claimed_by_another_entry() {
        let gmt = "@article{chen2025gmt, title={GMT: General Motion Tracking for Humanoid Whole-Body Control}, author={Zixuan Chen}, year={2025}}";
        let sonic = "@article{luo2026sonic, title={SONIC: Supersizing Motion Tracking for Natural Humanoid Whole-Body Control}, author={Zhengyi Luo}, year={2026}, doi={10.1126/scirobotics.aed4592}}";
        let project = TestProject::with_bib(&format!("{gmt}\n\n{sonic}\n"));
        let proposed = "@article{chen2025gmt, title={SONIC: Supersizing motion tracking for natural humanoid whole-body control}, author={Zixuan Chen}, year={2026}, doi={10.1126/SCIROBOTICS.AED4592}}";
        let error =
            apply(&project.root, "references.bib", "chen2025gmt", gmt, proposed).unwrap_err();
        assert!(error.contains("luo2026sonic"), "{error}");
        assert_eq!(project.read_bib(), format!("{gmt}\n\n{sonic}\n"));
    }

    #[test]
    fn a_value_joined_with_a_hash_is_not_written_over() {
        use crate::papers::{with_values, Conflict};
        let choice = |field: &str| Conflict {
            field: field.into(),
            in_file: String::new(),
            found: "B".into(),
        };
        for value in ["\"A\" # \" and C\"", "{A} # jan", "jan # \"a, b\""] {
            let entry = format!("@misc{{held,\n  author = {value},\n  year = {{2020}},\n}}");
            assert_eq!(with_values(&entry, &[choice("author")]), None, "{value}");
            assert!(with_values(&entry, &[choice("year")]).is_some(), "{value}");
        }
    }

    /// The three rules of comparing a cited entry with its page, over
    /// generated entries: nothing is written until a value is chosen, only the
    /// chosen fields change (and change back to the same bytes), and every
    /// blank title, author or year is named, as is every different one,
    /// journal, conference or DOI. A year an entry states only as a date is
    /// not compared.
    #[test]
    fn a_page_comparison_changes_only_what_is_chosen() {
        use crate::papers::{with_values, CitationReport, Conflict};
        // Per field: the entry's value, the same value spelled another way,
        // and a different one.
        const VALUES: [(&str, [&str; 3]); 6] = [
            ("title", ["Building Effective Agents", "{Building} effective agents", "Agents"]),
            (
                "author",
                ["Schluntz, Erik and Zhang, Barry", "Erik Schluntz and Barry Zhang", "{Anthropic}"],
            ),
            ("year", ["2025", "2025", "2024"]),
            ("journal", ["Journal of Agents", "{Journal} of agents", "Nature"]),
            ("booktitle", ["Proceedings of Agents", "proceedings of agents", "ICML"]),
            ("doi", ["10.1000/a", "https://doi.org/10.1000/A", "10.1000/b"]),
        ];
        let mut state = 0x1305_u64;
        let mut pick = |bound: u64| {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (state >> 33) % bound
        };
        for case in 0..600 {
            let newline = ["\n", "\r\n"][pick(2) as usize];
            let quoted = pick(3) == 0;
            // Each field's name, what stands before its value, and the value.
            let mut fields = vec![("howpublished", " = ", "{Web}".to_string())];
            let mut record = vec!["url = {https://example.org/a}".to_string()];
            let (mut missing, mut differing) = (Vec::new(), Vec::new());
            let stand_in = pick(4) == 0;
            // An editor stands for the author, and a date says the year.
            let (editor, date) = (pick(4) == 0, pick(4) == 0);
            if editor {
                fields.push(("editor", " = ", "{Roe, Rick}".into()));
            }
            if date {
                fields.push(("date", " = ", "{2025-01-02}".into()));
            }
            for (index, (name, [held, respelled, other])) in VALUES.into_iter().enumerate() {
                // Absent, blank or stated in the entry.
                let in_entry = pick(4);
                match in_entry {
                    0 => {}
                    1 => fields.push((name, " = ", "{}".into())),
                    _ if quoted => fields.push((name, " = ", format!("\"{held}\""))),
                    _ => fields.push((name, "=", format!("{{{held}}}"))),
                }
                let stood_for = (name == "author" && editor) || (name == "year" && date);
                if index < 3 && in_entry < 2 && !stood_for {
                    missing.push(name);
                }
                // Absent, the same or different on the page.
                let on_page = pick(3);
                if on_page > 0 {
                    let value = [respelled, other][on_page as usize - 1];
                    record.push(format!("{name} = {{{value}}}"));
                }
                if in_entry > 1 && on_page == 2 && !(name == "author" && stand_in) {
                    differing.push(name);
                }
            }
            if pick(2) == 0 {
                fields.reverse();
            }
            let separator = format!(",{newline}  ");
            let written = |fields: &[(&str, &str, String)]| {
                let lines: Vec<String> = fields
                    .iter()
                    .map(|(name, equals, value)| format!("{name}{equals}{value}"))
                    .collect();
                format!("@misc{{held,{newline}  {}{newline}}}", lines.join(&separator))
            };
            let entry = written(&fields);
            let record = format!("@misc{{page,{newline}  {}{newline}}}", record.join(&separator));
            let taken = pick(4) == 0;
            let doi = if taken { "doi={10.1000/b}, " } else { "" };
            let other =
                format!("@misc{{other, title={{Other}},  {doi}author = {{A}}, year={{2020}}}}");
            let file = format!("% kept{newline}{entry}{newline}{other}{newline}");
            let project = TestProject::with_bib(&file);
            let root = &project.root;
            let context = format!("case {case}: {entry} / {record}");

            let (path, read) = primary_entry(root, "held").unwrap().expect(&context);
            assert_eq!(read, entry, "{context}");
            let evidence = serde_json::json!({"fields": {"author": {"stand_in": stand_in}}});
            let report = CitationReport::of_entry(&read, &record, Some(&evidence)).expect(&context);
            let mut listed: Vec<&str> =
                report.conflicts.iter().map(|it| it.field.as_str()).collect();
            listed.sort_by_key(|name| VALUES.iter().position(|(field, _)| field == name));
            assert_eq!(listed, differing, "{context}");
            assert_eq!(report.missing, missing, "{context}");
            let chosen: Vec<Conflict> =
                report.conflicts.iter().filter(|_| pick(2) == 0).cloned().collect();
            // What the file should then hold, from the generator's own parts.
            for (name, _, value) in &mut fields {
                if chosen.iter().any(|choice| choice.field == *name) {
                    let index = VALUES.iter().position(|(field, _)| field == name).unwrap();
                    *value = format!("{{{}}}", VALUES[index].1[2]);
                }
            }
            let expected = written(&fields);
            let after = with_values(&read, &chosen).expect(&context);
            assert_eq!(after, expected, "{context}");
            assert_eq!(project.read_bib(), file, "{context}");
            if chosen.is_empty() {
                continue;
            }

            if taken && chosen.iter().any(|choice| choice.field == "doi") {
                let refused = choose(root, &path, "held", &read, &after).unwrap_err();
                assert!(refused.contains("DOI already used"), "{context}: {refused}");
                assert_eq!(project.read_bib(), file, "{context}");
                continue;
            }
            choose(root, &path, "held", &read, &after).expect(&context);
            let changed = file.replacen(&entry, &expected, 1);
            assert_eq!(project.read_bib(), changed, "{context}");

            // A file changed since is not written.
            let stale = choose(root, &path, "held", &read, &read).unwrap_err();
            assert!(stale.contains("changed"), "{context}: {stale}");
            assert_eq!(project.read_bib(), changed, "{context}");

            choose(root, &path, "held", &after, &read).expect(&context);
            assert_eq!(project.read_bib(), file, "{context}");
        }
    }
}
