//! Settings › Appearance › Recent projects (`recentProjectsShown`): how many
//! recent projects the title bar's project menu lists, 5 unless the writer
//! picks another of the choices Settings offers.

use serde_json::Value;

use super::js_number;

/// What the project menu lists when the writer has not chosen.
pub const DEFAULT_RECENT_PROJECTS_SHOWN: u8 = 5;

/// The counts Settings offers, in order.
pub const RECENT_PROJECTS_SHOWN_CHOICES: [u8; 4] = [3, 5, 8, 10];

/// A stored count: a missing or unusable one is the default, a number
/// Settings does not offer (a hand edit) the choice nearest to it, the
/// smaller on a tie.
pub fn read(value: Option<&Value>) -> u8 {
    let Some(number) = js_number(value).filter(|number| number.is_finite()) else {
        return DEFAULT_RECENT_PROJECTS_SHOWN;
    };
    RECENT_PROJECTS_SHOWN_CHOICES
        .iter()
        .copied()
        .min_by(|a, b| {
            let distance = |choice: &u8| (f64::from(*choice) - number).abs();
            distance(a).total_cmp(&distance(b))
        })
        .unwrap_or(DEFAULT_RECENT_PROJECTS_SHOWN)
}

/// The command palette's share of `shown`: three of the default five, two
/// of three, five of eight, six of ten (three fifths, rounded).
pub fn palette_recent_projects(shown: u8) -> usize {
    (usize::from(shown) * 3 + 2) / 5
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Appearance;
    use serde_json::json;

    #[test]
    fn the_project_menu_lists_five_until_the_writer_picks_another() {
        let shown = |stored| Appearance::from_value(&stored, false).recent_projects_shown;
        assert_eq!(shown(json!({})), 5);
        assert_eq!(shown(json!({ "recentProjectsShown": 3 })), 3);
        assert_eq!(shown(json!({ "recentProjectsShown": 8 })), 8);
        assert_eq!(shown(json!({ "recentProjectsShown": "10" })), 10);
        // A hand-edited count takes the nearest choice Settings offers.
        assert_eq!(shown(json!({ "recentProjectsShown": 0 })), 3);
        assert_eq!(shown(json!({ "recentProjectsShown": 7 })), 8);
        assert_eq!(shown(json!({ "recentProjectsShown": 99 })), 10);
        assert_eq!(shown(json!({ "recentProjectsShown": "many" })), 5);
        let stored = serde_json::to_value(Appearance {
            recent_projects_shown: 8,
            ..Appearance::default()
        })
        .unwrap();
        assert_eq!(stored["recentProjectsShown"], json!(8));
        assert_eq!(shown(stored), 8);
    }

    #[test]
    fn the_palette_lists_three_fifths_of_the_menu_count() {
        let counts: Vec<usize> = RECENT_PROJECTS_SHOWN_CHOICES
            .iter()
            .map(|shown| palette_recent_projects(*shown))
            .collect();
        assert_eq!(counts, [2, 3, 5, 6]);
    }
}
