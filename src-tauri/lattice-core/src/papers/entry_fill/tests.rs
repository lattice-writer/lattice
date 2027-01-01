//! What citing a page again may add to its entry, and what counts as another
//! value. That it keeps every value over all combinations is checked in
//! `citation_report`'s tests.

use super::*;

fn filled(entry: &str, record: &str) -> String {
    fill(entry, record, false).unwrap()
}

/// Reported 2026-12: World Labs is one name, not Labs, World. Its braces are
/// the one change to a value an entry has; another author stays.
#[test]
fn an_organisations_name_gains_its_braces_and_no_other_author_changes() {
    let entry =
        |author: &str| format!("@misc{{atlas,\n  author = {author},\n  year = {{2026}}\n}}");
    let record = entry("{{World Labs}}");
    for spelled in ["{World Labs}", "{Labs, World}", "\"World Labs\""] {
        assert_eq!(filled(&entry(spelled), &record), record, "{spelled}");
    }
    for other in ["{Atlas Team}", "{World Labs and Li Fei-Fei}", "{{World Labs}}"] {
        assert_eq!(filled(&entry(other), &record), entry(other), "{other}");
    }
}

/// An empty field is filled only with what belongs to the venue, year and
/// arXiv work the entry names, or the entry would mix two records.
#[test]
fn details_of_another_venue_or_year_stay_out() {
    let record = "@article{page, title={Atlas}, year={2026}, month=dec, journal={Distill}, volume={3}, pages={1--9}, eprint={2612.12474}, archiveprefix={arXiv}, doi={10.23915/distill.00042}}";
    let entry = |rest: &str| format!("@article{{atlas, title={{Atlas}}, {rest}}}");
    let added = |rest: &str| -> Vec<String> {
        let before = entry(rest);
        let (old, new) = (entry_fields(&before).unwrap(), filled(&before, record));
        let new = entry_fields(&new).unwrap();
        new.into_keys().filter(|name| !old.contains_key(name)).collect()
    };
    let all = ["archiveprefix", "doi", "eprint", "journal", "month", "pages", "volume", "year"];
    assert_eq!(added("keywords={mine}"), all);
    assert_eq!(
        added("journal={Distill}, year={2026}"),
        ["archiveprefix", "doi", "eprint", "month", "pages", "volume"]
    );
    assert_eq!(added("journal={World Labs Blog}, year={2025}"), ["archiveprefix", "eprint"]);
    // The entry names its arXiv work in its journal.
    assert_eq!(added("journal={arXiv preprint arXiv:2612.12474}, year={2026}"), ["month"]);
    // An address printed through howpublished names no venue.
    assert!(added("howpublished={\\url{https://worldlabs.ai/blog/atlas-paper}}, year={2026}")
        .contains(&"journal".to_string()));
    assert!(!added("howpublished={World Labs blog}, year={2026}").contains(&"journal".to_string()));
}

/// The page of a paper the writer upgraded to its publication still gives the
/// arXiv preprint: where and when that appeared is no disagreement. A page
/// without an arXiv number is no preprint, so its year is one.
#[test]
fn a_preprints_record_does_not_dispute_its_publication() {
    let published = "@inproceedings{he2016deep, title={Deep Residual Learning for Image Recognition}, author={He, Kaiming and Zhang, Xiangyu}, booktitle={CVPR}, year={2016}}";
    let preprint = "@misc{page, title={Deep Residual Learning for Image Recognition}, author={Kaiming He and Xiangyu Zhang}, year={2015}, eprint={1512.03385}, archiveprefix={arXiv}}";
    assert_eq!(conflicts(published, preprint, &[]), [""; 0]);
    let other_authors = preprint.replace("Kaiming He and Xiangyu Zhang", "Jian Sun");
    assert_eq!(conflicts(published, &other_authors, &[]), ["author"]);
    let page = preprint.replace(", eprint={1512.03385}, archiveprefix={arXiv}", "");
    assert_eq!(conflicts(published, &page, &[]), ["year"]);
}

/// A person who checked an entry writes names their own way; only other
/// people, another order or a shorter list is a disagreement.
#[test]
fn the_same_people_written_another_way_are_no_conflict() {
    let debates = "Sophie L. Wang and R. Preston Hess and Brian Cheung and Phillip Isola";
    for same in [
        "Wang, Sophie L. and Hess, R. Preston and Cheung, Brian and Isola, Phillip",
        "Wang, S. and Hess, R. and Cheung, B. and Isola, P.",
        "{Sophie L. Wang} and R. Preston Hess and Brian Cheung and Phillip Isola",
        "Wang, Sophie L. and others",
    ] {
        assert!(same_value("author", same, debates), "{same}");
        assert!(same_value("author", debates, same), "{same}");
    }
    for other in [
        "Sophie L. Wang",
        "Phillip Isola and Brian Cheung and R. Preston Hess and Sophie L. Wang",
        "Wang, Sam and Hess, R. Preston and Cheung, Brian and Isola, Phillip",
        "Isola, Phillip and others",
    ] {
        assert!(!same_value("author", other, debates), "{other}");
    }
    assert!(same_value("author", r#"Garc{\'i}a, Mar{\'\i}a"#, "María García"));
    assert!(same_value("title", "{GEN-1.5}: One-Shot Learners", "GEN-1.5: One-shot learners"));
    assert!(!same_value("title", "GEN-1.5", "GEN-1.6"));
    assert!(same_value("year", "2026", "2026-12-07") && !same_value("year", "2025", "2026"));
}

/// A bare value joined with `#` still runs to its comma, so a field can follow
/// it.
#[test]
fn a_field_follows_a_bare_value_joined_with_a_hash() {
    let entry = "@misc{a,\n  title = {Atlas},\n  month = jan # \"~15\"\n}";
    let record = "@misc{page, title={Atlas}, year={2026}}";
    let expected = "@misc{a,\n  title = {Atlas},\n  month = jan # \"~15\",\n  year = {2026}\n}";
    assert_eq!(filled(entry, record), expected);
}
