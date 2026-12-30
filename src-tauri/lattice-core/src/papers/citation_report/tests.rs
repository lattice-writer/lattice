//! Requested 2026-12, about pages whose entries a person had checked and
//! completed by hand: citing the same address again never replaces a value the
//! entry has, a page that states another value is reported beside it, and a
//! field no source gives is reported missing instead of guessed or passed over.

use super::*;
use crate::papers::entry_fill::fill;

/// A field of the page, with the delimiters BibTeX gives its value: as the
/// page states it, the same in the writer's spelling, and something else.
struct Field {
    name: &'static str,
    found: &'static str,
    same: &'static str,
    other: &'static str,
}

const FIELDS: [Field; 4] = [
    Field {
        name: "title",
        found: "{Evaluate with Cross-Entropy? No, Compute Efficiency!}",
        same: "{Evaluate with {Cross-Entropy}? {No}, compute efficiency!}",
        other: "{What is Compute Efficiency?}",
    },
    Field {
        name: "author",
        found: "{Kevin Y. Li}",
        same: "{Li, Kevin Y.}",
        other: "{{Goomba AI Lab}}",
    },
    Field { name: "year", found: "{2026}", same: "2026", other: "{2025}" },
    Field {
        name: "journal",
        found: "{Goomba Lab Blog}",
        same: "\"Goomba Lab blog\"",
        other: "{Distill}",
    },
];
const KEPT: [(&str, &str); 2] = [
    ("keywords", "{compute, to read}"),
    ("url", "{https://goombalab.github.io/blog/2026/compute-efficiency/}"),
];

/// What the entry says in a field before the page is read again.
#[derive(Clone, Copy, PartialEq)]
enum Held {
    Nothing,
    Blank,
    Same,
    Other,
}

/// What the reading says in it. Only an author can be the site's name.
#[derive(Clone, Copy, PartialEq)]
enum Found {
    Nothing,
    Value,
    SiteName,
}

const SITE_NAME: &str = "{{Goomba AI Lab}}";

/// One undelimited value, as reports carry them.
fn inside(value: &str) -> String {
    value[1..value.len() - 1].to_string()
}

/// Every combination of the four states of title, author, year and journal in
/// the entry, each stated or not by the page, in both layouts writers use.
/// The expected texts and lists are written out from the rules, apart from the
/// code under test.
#[test]
fn citing_a_page_again_keeps_every_value_and_accounts_for_title_author_and_year() {
    let mut cases = 0;
    for case in 0..4usize.pow(4) * (2 * 3 * 2 * 2) * 2 {
        let mut rest = case;
        let mut pick = |choices: usize| {
            let choice = rest % choices;
            rest /= choices;
            choice
        };
        let held: [Held; 4] =
            std::array::from_fn(|_| [Held::Nothing, Held::Blank, Held::Same, Held::Other][pick(4)]);
        let found: [Found; 4] = std::array::from_fn(|index| {
            let choices = if FIELDS[index].name == "author" { 3 } else { 2 };
            [Found::Nothing, Found::Value, Found::SiteName][pick(choices)]
        });
        let (gap, equals) = [("\n  ", " = "), ("", "=")][pick(2)];
        let entry_of = |kind: &str, fields: &[(&str, &str)]| {
            let fields = fields.iter().map(|(name, value)| format!("{gap}{name}{equals}{value}"));
            format!("@{kind}{{li2026evaluate,{}}}", fields.collect::<Vec<_>>().join(","))
        };

        let (mut before, mut in_place, mut appended) = (Vec::new(), Vec::new(), Vec::new());
        let (mut record, mut sources) = (Vec::new(), Sources::new());
        let (mut missing, mut conflicts, mut filled) = (Vec::new(), Vec::new(), Vec::new());
        // For title, author and year: is a source told, and does it have a value?
        let mut told: Vec<(&str, Option<bool>)> = Vec::new();
        for (field, (held, found)) in FIELDS.iter().zip(held.into_iter().zip(found)) {
            let name = field.name;
            let value = match found {
                Found::Nothing => None,
                Found::Value => Some(field.found),
                Found::SiteName => Some(SITE_NAME),
            };
            let fact = name != "journal";
            if let Some(value) = value {
                record.push((name, value));
            }
            if fact {
                let looked = Checked { place: "the site's feed".into(), ..Default::default() };
                let source = FieldSource {
                    value: value.map(inside),
                    stand_in: found == Found::SiteName,
                    checked: if value.is_none() { vec![looked] } else { Vec::new() },
                    ..Default::default()
                };
                sources.insert(name.into(), source);
            }
            let own = match held {
                Held::Nothing => None,
                Held::Blank => Some("{}"),
                Held::Same => Some(field.same),
                Held::Other => Some(field.other),
            };
            before.extend(own.map(|own| (name, own)));
            if matches!(held, Held::Same | Held::Other) {
                in_place.extend(own.map(|own| (name, own)));
                if held == Held::Other && found == Found::Value {
                    conflicts.push((name.into(), inside(field.other), inside(field.found)));
                }
                // The site's name neither supports nor disputes a person's.
                let speaks =
                    found == Found::Value || (found == Found::SiteName && held == Held::Other);
                told.extend(fact.then_some((name, speaks.then_some(true))));
                continue;
            }
            match (value, held) {
                (Some(value), Held::Blank) => in_place.push((name, value)),
                (Some(value), _) => appended.push((name, value)),
                (None, _) => in_place.extend(own.map(|own| (name, own))),
            }
            if value.is_some() {
                filled.push(name.to_string());
            } else if fact {
                missing.push(name.to_string());
            }
            told.extend(fact.then_some((name, Some(value.is_some()))));
        }
        before.extend(KEPT);
        in_place.extend(KEPT);
        in_place.extend(appended);
        record.push(KEPT[1]);
        filled.sort();

        let (before, record) = (entry_of("misc", &before), entry_of("article", &record));
        // An @misc prints no journal, so one that gains it takes its type.
        let kind = if filled.contains(&"journal".into()) { "article" } else { "misc" };
        let context = format!("{before}\n{record}");
        let after = fill(&before, &record, false).unwrap();
        assert_eq!(after, entry_of(kind, &in_place), "{context}");

        let report = CitationReport::new(Some(&before), &after, &record, &sources).unwrap();
        assert_eq!(report.missing, missing, "{context}");
        assert_eq!(report.filled, filled, "{context}");
        assert_eq!(report.replaced, [""; 0], "{context}");
        let reported: Vec<_> =
            report.conflicts.into_iter().map(|it| (it.field, it.in_file, it.found)).collect();
        assert_eq!(reported, conflicts, "{context}");
        for (name, expected) in told {
            let source = report.fields.get(name);
            assert_eq!(source.map(|it| it.value.is_some()), expected, "{name} of {context}");
            // A missing field says where it was looked for.
            assert!(expected != Some(false) || !source.unwrap().checked.is_empty(), "{context}");
        }
        let step = report.next_step.is_some();
        assert_eq!(step, !(missing.is_empty() && conflicts.is_empty()), "{context}");
        cases += 1;
    }
    assert_eq!(cases, 12288);
}
