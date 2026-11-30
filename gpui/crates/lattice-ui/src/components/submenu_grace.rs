//! A submenu kept open while the pointer crosses other rows on its way to
//! it, as Radix's submenus are: the triangle from where the pointer left the
//! submenu's row to the submenu's near edge, and the grace it may rest.

use std::time::{Duration, Instant};

use gpui::{Bounds, Pixels, Point, point};

/// How long the pointer may rest on another row, on its way to an open
/// submenu, before that row takes over (Radix's pointer grace).
pub(super) const SUBMENU_GRACE: Duration = Duration::from_millis(300);

/// Where the pointer last stood on an open submenu's row, and since when it
/// has been on another row on its way to the submenu.
#[derive(Clone, Copy, Default)]
pub(super) struct Grace {
    pub(super) origin: Option<Point<Pixels>>,
    pub(super) since: Option<Instant>,
}

/// Whether `pointer` is on its way from `origin` (where it left the
/// submenu's row) to `submenu`: inside the triangle from `origin` to the
/// submenu's near edge, as Radix's submenus keep open.
pub(super) fn heading_to_submenu(
    origin: Point<Pixels>,
    submenu: Bounds<Pixels>,
    pointer: Point<Pixels>,
) -> bool {
    let edge = if submenu.left() >= origin.x {
        submenu.left()
    } else {
        submenu.right()
    };
    let (a, b, c) = (
        origin,
        point(edge, submenu.top()),
        point(edge, submenu.bottom()),
    );
    let side = |p: Point<Pixels>, q: Point<Pixels>, r: Point<Pixels>| {
        f32::from(q.x - p.x) * f32::from(r.y - p.y) - f32::from(q.y - p.y) * f32::from(r.x - p.x)
    };
    let (d1, d2, d3) = (
        side(a, b, pointer),
        side(b, c, pointer),
        side(c, a, pointer),
    );
    let negative = d1 < 0. || d2 < 0. || d3 < 0.;
    let positive = d1 > 0. || d2 > 0. || d3 > 0.;
    !(negative && positive)
}

/// The submenu the lit row `at` opens: the pointer lighting a submenu row
/// opens it, as Radix's do; the keys open one only with →, Enter or Space,
/// so a highlight they move onto the row closes the one open.
pub(super) fn submenu_lit(at: usize, is_submenu: bool, by_pointer: bool) -> Option<(usize, bool)> {
    (is_submenu && by_pointer).then_some((at, false))
}

/// Whether an open submenu stays open while another row is lit: only when
/// the pointer lit it, on its way from where it left the submenu's row to
/// the submenu, and has not rested there for the grace yet. A key move
/// switches at once.
pub(super) fn hold_submenu(
    by_pointer: bool,
    grace: Grace,
    submenu: Option<Bounds<Pixels>>,
    pointer: Point<Pixels>,
) -> bool {
    let waited = grace.since.map_or(Duration::ZERO, |since| since.elapsed());
    by_pointer
        && waited < SUBMENU_GRACE
        && grace.origin.zip(submenu).is_some_and(|(origin, bounds)| {
            pointer != origin && heading_to_submenu(origin, bounds, pointer)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::px;

    #[test]
    fn the_pointer_keeps_a_submenu_open_on_its_way_there() {
        // A submenu 160 wide beside its row, which the pointer left at
        // (100, 50): the submenu's near edge runs from (110, 40) to (110, 200).
        let submenu = Bounds::new(point(px(110.), px(40.)), gpui::size(px(160.), px(160.)));
        let origin = point(px(100.), px(50.));
        // Down and to the right, toward its third row: on the way.
        assert!(heading_to_submenu(
            origin,
            submenu,
            point(px(105.), px(80.))
        ));
        // Straight down the parent menu, or back left: not.
        assert!(!heading_to_submenu(
            origin,
            submenu,
            point(px(100.), px(90.))
        ));
        assert!(!heading_to_submenu(
            origin,
            submenu,
            point(px(80.), px(60.))
        ));
        // A submenu that opened to the left, against the window's edge.
        let left = Bounds::new(point(px(-70.), px(40.)), gpui::size(px(160.), px(160.)));
        assert!(heading_to_submenu(origin, left, point(px(95.), px(70.))));
        assert!(!heading_to_submenu(origin, left, point(px(105.), px(70.))));
    }

    #[test]
    fn only_the_pointer_opens_a_submenu_by_lighting_its_row() {
        assert_eq!(submenu_lit(2, true, true), Some((2, false)));
        assert_eq!(submenu_lit(2, true, false), None);
        assert_eq!(submenu_lit(3, false, true), None);
    }

    #[test]
    fn only_the_pointer_on_its_way_holds_a_submenu_open() {
        let submenu = Some(Bounds::new(
            point(px(110.), px(40.)),
            gpui::size(px(160.), px(160.)),
        ));
        let left_row = Grace {
            origin: Some(point(px(100.), px(50.))),
            since: None,
        };
        let on_the_way = point(px(105.), px(80.));
        // The pointer crossing a row toward the submenu holds it.
        assert!(hold_submenu(true, left_row, submenu, on_the_way));
        // The keys moving the highlight there switch at once, as Radix's do.
        assert!(!hold_submenu(false, left_row, submenu, on_the_way));
        // A pointer that rested on that row past the grace switches.
        let rested = Grace {
            since: Some(Instant::now() - SUBMENU_GRACE),
            ..left_row
        };
        assert!(!hold_submenu(true, rested, submenu, on_the_way));
        // With no recorded exit from the submenu's row, nothing holds.
        assert!(!hold_submenu(true, Grace::default(), submenu, on_the_way));
    }
}
