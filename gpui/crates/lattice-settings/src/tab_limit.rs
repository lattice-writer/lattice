//! Settings › Appearance › Open tabs' limit (`maxOpenTabs`): 10 unless the
//! writer sets another, and held to a range the strip can still be read at.

use serde_json::Value;

use super::js_number;

/// What a window keeps open when the writer has not chosen.
pub const DEFAULT_OPEN_TAB_LIMIT: u16 = 10;

/// The most document tabs a window keeps open (`maxOpenTabs`): 0 for no
/// limit; a limit the strip can still be read at, 2 to 40.
pub const OPEN_TAB_LIMIT_RANGE: (u16, u16) = (2, 40);

/// A stored tab limit: a missing or unusable one is the default, 0 is no
/// limit, anything below two as no limit too
/// (a strip always holds the tab in front), and a larger number held to the
/// range.
pub fn read(value: Option<&Value>) -> u16 {
    match js_number(value) {
        Some(number) if number >= 2. => {
            (number.round() as u16).clamp(OPEN_TAB_LIMIT_RANGE.0, OPEN_TAB_LIMIT_RANGE.1)
        }
        Some(_) => 0,
        None => DEFAULT_OPEN_TAB_LIMIT,
    }
}

#[cfg(test)]
mod tests {
    use crate::{Appearance, OPEN_TAB_LIMIT_RANGE};
    use serde_json::json;

    #[test]
    fn the_tab_limit_is_ten_until_it_is_set() {
        let appearance = |stored| Appearance::from_value(&stored, false).max_open_tabs;
        assert_eq!(appearance(json!({})), 10);
        assert_eq!(appearance(json!({ "maxOpenTabs": 0 })), 0);
        // One tab is no limit at all: a strip always holds the one in front.
        assert_eq!(appearance(json!({ "maxOpenTabs": 1 })), 0);
        assert_eq!(appearance(json!({ "maxOpenTabs": 8 })), 8);
        assert_eq!(appearance(json!({ "maxOpenTabs": "12" })), 12);
        assert_eq!(appearance(json!({ "maxOpenTabs": 7.6 })), 8);
        assert_eq!(
            appearance(json!({ "maxOpenTabs": 999 })),
            OPEN_TAB_LIMIT_RANGE.1
        );
        assert_eq!(appearance(json!({ "maxOpenTabs": "many" })), 10);
        let stored = serde_json::to_value(Appearance {
            max_open_tabs: 15,
            ..Appearance::default()
        })
        .unwrap();
        assert_eq!(stored["maxOpenTabs"], json!(15));
        assert_eq!(appearance(stored), 15);
    }
}
