//! The choices of Settings' three font selects (the source editor's, the
//! visual editor's and the terminal's): the default, the faces Lattice names,
//! then the families this computer has installed.

use std::collections::HashMap;

use gpui::SharedString;
use lattice_i18n::t;

use super::appearance_pane::Face;

/// The families a select can offer, out of everything the text system knows:
/// sorted by name, without macOS's internal ones (a leading dot) and without
/// any the settings file could not keep as written.
pub(super) fn installed_families(all: Vec<String>) -> Vec<String> {
    let mut families: Vec<String> = all
        .into_iter()
        .filter(|name| !name.starts_with('.'))
        .filter(|name| {
            let value = serde_json::Value::String(name.clone());
            lattice_settings::normalize_font_name(Some(&value)) == *name
        })
        .collect();
    families.sort_by_cached_key(|name| (name.to_lowercase(), name.clone()));
    families.dedup();
    families
}

/// Each family's Chinese names ("苹方-简" for PingFang SC), for those that
/// have any.
pub(super) type FontNames = HashMap<String, ChineseNames>;

#[derive(Default)]
pub(super) struct ChineseNames {
    /// The Simplified Chinese name, which the system font panel shows on a
    /// Chinese system.
    pub simplified: Option<String>,
    /// Every Chinese name, Traditional ones too, for the search.
    pub all: Vec<String>,
}

/// Read from each font's `name` table: Core Text's own localized name follows
/// the system's language only, and a search takes a Chinese name on any.
#[cfg(target_os = "macos")]
pub(super) fn font_names(families: &[String]) -> FontNames {
    const NAME_TABLE: u32 = u32::from_be_bytes(*b"name");
    families
        .iter()
        .filter_map(|family| {
            let font = core_text::font::new_from_name(family, 12.).ok()?;
            // Core Text answers a name it does not know with another font.
            if !font.family_name().eq_ignore_ascii_case(family) {
                return None;
            }
            let names = chinese_names(font.get_font_table(NAME_TABLE)?.bytes());
            (!names.all.is_empty()).then(|| (family.clone(), names))
        })
        .collect()
}

#[cfg(not(target_os = "macos"))]
pub(super) fn font_names(_: &[String]) -> FontNames {
    FontNames::new()
}

#[cfg(target_os = "macos")]
fn chinese_names(table: &[u8]) -> ChineseNames {
    use ttf_parser::{PlatformId, name_id};

    let mut names = ChineseNames::default();
    let Some(table) = ttf_parser::name::Table::parse(table) else {
        return names;
    };
    // The typographic family first: the plain one may carry a weight.
    for id in [name_id::TYPOGRAPHIC_FAMILY, name_id::FAMILY] {
        for name in table.names.into_iter().filter(|name| name.name_id == id) {
            // Windows' language ids, then the Macintosh script and language
            // pairs that Apple's STSong and its like name themselves with.
            let (text, simplified) = match (name.platform_id, name.encoding_id, name.language_id) {
                (PlatformId::Windows, _, 0x0804 | 0x1004) => (name.to_string(), true),
                (PlatformId::Windows, _, 0x0404 | 0x0c04 | 0x1404) => (name.to_string(), false),
                (PlatformId::Macintosh, 25, 33) => (decode(encoding_rs::GBK, name.name), true),
                (PlatformId::Macintosh, 2, 19) => (decode(encoding_rs::BIG5, name.name), false),
                _ => continue,
            };
            let Some(text) = text else { continue };
            if simplified {
                names.simplified.get_or_insert_with(|| text.clone());
            }
            if !names.all.contains(&text) {
                names.all.push(text);
            }
        }
    }
    names
}

#[cfg(target_os = "macos")]
fn decode(encoding: &'static encoding_rs::Encoding, bytes: &[u8]) -> Option<String> {
    encoding
        .decode_without_bom_handling_and_without_replacement(bytes)
        .map(|text| text.into_owned())
}

/// What one font select lists.
pub(super) struct FontChoices {
    /// The stored value each option writes; "" is the default.
    pub families: Vec<String>,
    pub labels: Vec<SharedString>,
    /// The option that stands for the stored value.
    pub selected: usize,
    /// Options from here on are listed only for a search.
    pub search_only_from: usize,
}

/// `default`, the named `faces`, then `listed`; `more` is listed only for a
/// search. The `stored` face is always one of them and is the selected one,
/// said to be missing when `installed` has no such family.
pub(super) fn font_choices(
    default: SharedString,
    faces: &[Face],
    listed: &[String],
    more: &[String],
    installed: &[String],
    stored: &str,
) -> FontChoices {
    let same = |a: &str, b: &str| a.to_lowercase() == b.to_lowercase();
    // A named face is not listed a second time among the installed ones.
    let named = |name: &str| {
        faces
            .iter()
            .any(|(family, label)| same(family, name) || same(label, name))
    };
    let mut families = vec![String::new()];
    let mut labels = vec![default];
    for (family, label) in faces {
        families.push((*family).to_owned());
        labels.push((*label).into());
    }
    for name in listed.iter().filter(|name| !named(name)) {
        families.push(name.clone());
        labels.push(name.clone().into());
    }
    let mut search_only_from = families.len();
    for name in more.iter().filter(|name| !named(name)) {
        families.push(name.clone());
        labels.push(name.clone().into());
    }
    // As stored, else the same family in another case, as the system reads it.
    let found = families
        .iter()
        .position(|family| family == stored)
        .or_else(|| families.iter().position(|family| same(family, stored)));
    let selected = found.unwrap_or_else(|| {
        let label = if installed.iter().any(|name| same(name, stored)) {
            stored.to_owned().into()
        } else {
            t!("{0} (not installed)", stored).into()
        };
        // Right under the default, where it is seen as the list opens.
        families.insert(1, stored.to_owned());
        labels.insert(1, label);
        search_only_from += 1;
        1
    });
    FontChoices {
        families,
        labels,
        selected,
        search_only_from,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every stored name of each kind against every set of installed families:
    /// the stored face is the one selected, choosing it writes it back, and it
    /// is said to be missing exactly when no installed family has its name.
    #[test]
    fn the_stored_face_is_always_listed_and_selected() {
        const FACES: &[Face] = &[("ui-monospace", "SF Mono"), ("Menlo", "Menlo")];
        const FAMILIES: &[&str] = &["Menlo", "SF Mono", "Fira Code", "PingFang SC"];
        const STORED: &[&str] = &[
            "",
            "ui-monospace",
            "Menlo",
            "menlo",
            "SF Mono",
            "Fira Code",
            "fira code",
            "PingFang SC",
            "No Such Face",
        ];
        for set in 0..1 << FAMILIES.len() {
            let installed: Vec<String> = (0..FAMILIES.len())
                .filter(|ix| set & (1 << ix) != 0)
                .map(|ix| FAMILIES[ix].to_owned())
                .collect();
            let (listed, more): (Vec<String>, Vec<String>) = installed
                .iter()
                .cloned()
                .partition(|name| name.contains("Code"));
            for faces in [FACES, &[]] {
                for stored in STORED {
                    let choices =
                        font_choices("Default".into(), faces, &listed, &more, &installed, stored);
                    let case = format!("{stored:?} with {installed:?}, {} faces", faces.len());
                    assert_eq!(choices.families.len(), choices.labels.len(), "{case}");
                    assert_eq!(choices.families[0], "", "{case}");
                    let chosen = &choices.families[choices.selected];
                    assert_eq!(chosen.to_lowercase(), stored.to_lowercase(), "{case}");
                    let known = stored.is_empty()
                        || installed
                            .iter()
                            .any(|name| name.eq_ignore_ascii_case(stored))
                        || faces
                            .iter()
                            .any(|(family, _)| family.eq_ignore_ascii_case(stored));
                    let label = &choices.labels[choices.selected];
                    assert_eq!(label.contains("(not installed)"), !known, "{case}");
                    // Every installed family can be picked, by a search at least.
                    for name in &installed {
                        assert!(
                            choices
                                .families
                                .iter()
                                .zip(&choices.labels)
                                .any(|(family, label)| family == name
                                    || label.as_ref() == name.as_str()),
                            "{name} in {case}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn internal_and_unsavable_families_are_left_out() {
        let all = ["zed", ".AppleSystemUIFont", "Menlo", "Bob's Hand", "Menlo"];
        assert_eq!(
            installed_families(all.map(String::from).to_vec()),
            ["Menlo", "zed"]
        );
    }
}
