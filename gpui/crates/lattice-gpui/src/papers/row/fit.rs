//! What a row's second line has room for at its width, in px: which actions
//! are buttons on it and which are behind ⋯, and what becomes of the venue.
//! The line is the panel's width less 60px.

/// An action's button, square.
pub const ACTION: f32 = 24.;
/// The most the citation key's button takes when it writes the key.
pub const KEY_MAX: f32 = 200.;
/// A lit line narrower than this shows its actions alone.
pub const BYLINE_FROM: f32 = 60.;
/// The lines the key is written on (a 460px panel), every action is a button
/// (300px), and Copy keeps its button beside ⋯ (210px).
const NAMED_FROM: f32 = 400.;
pub const ALL_FROM: f32 = 240.;
const COPY_FROM: f32 = 150.;
/// A venue name this short says nothing once cut.
const SHORT_VENUE_CHARS: usize = 16;
/// The least of a longer one worth showing.
const CUT_VENUE_MIN: f32 = 60.;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Act {
    Copy,
    Link,
    Edit,
    Remove,
}

#[derive(PartialEq, Eq, Debug)]
pub struct Actions {
    /// Copy's button writes the key beside its icon.
    pub named: bool,
    pub inline: Vec<Act>,
    /// Behind ⋯; empty draws no ⋯.
    pub menu: Vec<Act>,
}

impl Actions {
    /// The most these take of the line.
    #[cfg(test)]
    fn max_width(&self) -> f32 {
        let buttons = self.inline.len() + usize::from(!self.menu.is_empty());
        let named = if self.named { KEY_MAX - ACTION } else { 0. };
        buttons as f32 * ACTION + named
    }
}

/// A paper with a citation key can be copied, edited and removed; one with a
/// web address can be opened.
pub fn actions(line: f32, has_key: bool, has_link: bool) -> Actions {
    let mut inline: Vec<Act> = [
        (has_key, Act::Copy),
        (has_link, Act::Link),
        (has_key, Act::Edit),
        (has_key, Act::Remove),
    ]
    .into_iter()
    .filter_map(|(has, act)| has.then_some(act))
    .collect();
    let buttons = if line >= ALL_FROM {
        inline.len()
    } else if line >= COPY_FROM {
        usize::from(has_key)
    } else {
        0
    };
    // A menu of one is that one's own button.
    let menu = if inline.len() > 1 {
        inline.split_off(buttons.min(inline.len()))
    } else {
        Vec::new()
    };
    Actions {
        named: has_key && line >= NAMED_FROM,
        inline,
        menu,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Venue {
    Hidden,
    Whole,
    /// Ellipsized into the room left.
    Cut,
}

/// The venue gives way to the authors and year before it: `room` is what
/// they leave of the line, `width` the name's own and `chars` its length.
pub fn venue(room: f32, width: f32, chars: usize) -> Venue {
    if width <= room {
        Venue::Whole
    } else if chars > SHORT_VENUE_CHARS && room >= CUT_VENUE_MIN {
        Venue::Cut
    } else {
        Venue::Hidden
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // The user's report: a paper's venue and key ran under its actions. They
    // asked that the list show these without overlapping at any panel width.

    #[test]
    fn every_width_keeps_every_action_and_fits_them_on_the_line() {
        for line in 0..=2000 {
            for (has_key, has_link) in [(false, false), (false, true), (true, false), (true, true)]
            {
                let case = format!("line {line}, key {has_key}, link {has_link}");
                let drawn = actions(line as f32, has_key, has_link);
                let mut reachable = drawn.inline.clone();
                reachable.extend(&drawn.menu);
                for (act, has) in [
                    (Act::Copy, has_key),
                    (Act::Link, has_link),
                    (Act::Edit, has_key),
                    (Act::Remove, has_key),
                ] {
                    let times = reachable.iter().filter(|other| **other == act).count();
                    assert_eq!(times, usize::from(has), "{act:?} at {case}");
                }
                // The narrowest line is one button wide.
                if line >= 24 {
                    assert!(drawn.max_width() <= line as f32, "{drawn:?} at {case}");
                }
                assert!(!drawn.named || has_key, "{case}");
            }
        }
    }

    #[test]
    fn a_venue_is_whole_or_a_long_one_is_cut_with_60px_to_show() {
        for room in -200..=1200 {
            for width in 0..=1200 {
                for chars in [0, 1, 16, 17, 200] {
                    let (room, width) = (room as f32, width as f32);
                    let drawn = venue(room, width, chars);
                    let case = format!("room {room}, width {width}, {chars} chars");
                    assert_eq!(drawn == Venue::Whole, width <= room, "{case}");
                    assert_eq!(
                        drawn == Venue::Cut,
                        width > room && chars > 16 && room >= 60.,
                        "{case}"
                    );
                }
            }
        }
    }

    /// The approved widths: the key written from a 460px panel, four buttons
    /// from 300, Copy and ⋯ from 210, ⋯ alone below.
    #[test]
    fn the_actions_change_at_the_approved_panel_widths() {
        use Act::{Copy, Edit, Link, Remove};
        let at = |panel: f32| {
            let drawn = actions(panel - 60., true, true);
            (drawn.named, drawn.inline, drawn.menu)
        };
        let all = vec![Copy, Link, Edit, Remove];
        assert_eq!(at(460.), (true, all.clone(), vec![]));
        assert_eq!(at(459.), (false, all.clone(), vec![]));
        assert_eq!(at(300.), (false, all.clone(), vec![]));
        assert_eq!(at(299.), (false, vec![Copy], vec![Link, Edit, Remove]));
        assert_eq!(at(210.), (false, vec![Copy], vec![Link, Edit, Remove]));
        assert_eq!(at(209.), (false, vec![], all));
    }
}
