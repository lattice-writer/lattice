//! The region a WebView2's child window keeps (`win32.rs`), as plain
//! arithmetic so every platform's tests check it: the child window's size,
//! and the rectangles cut out of it, in its device pixels.

use gpui::{Bounds, Pixels, merge_overlay_bounds};

/// A region: the child window's width and height, and the rectangles
/// (left, top, right, bottom) cut out of it.
pub(crate) type Region = ([i32; 2], Vec<[i32; 4]>);

/// The region for a page placed at `document` of which its element shows
/// `visible`, under `overlays`, all in window space, at `scale` device
/// pixels to a GPUI pixel; none when nothing is cut away, so the window
/// keeps no region at all.
///
/// A page `hosted` in an overlay (Settings' page of Synara's, in its
/// dialog) stands above what holds it, as composition stands it on macOS:
/// an overlay covering all the page shows, its dialog's background and
/// dimming backdrop, are under it and cut nothing. What is drawn over part
/// of it, its dialog's close button, a menu or a tooltip, is still cut out.
/// An overlay covering all of a page in the root view hides it, as before.
///
/// Everything is measured in the window's device pixels and then made
/// relative to the child window's origin as `device_rect` places it, at
/// `round(document.origin × scale)`, so a fractional zoom shifts nothing;
/// in f64, as `device_rect` computes it, so both round a product near .5
/// the same way.
/// An overlay's hole rounds outward, so nothing of the page shows at its
/// edge; the shown area rounds inward, so the page shows nowhere past the
/// clip, and a side the clip leaves alone stays at the window's own edge.
pub(crate) fn region(
    document: Bounds<Pixels>,
    visible: Bounds<Pixels>,
    overlays: &[Bounds<Pixels>],
    hosted: bool,
    scale: f32,
) -> Option<Region> {
    let device = |value: Pixels| f64::from(value) * f64::from(scale);
    let [origin_x, origin_y] = [
        device(document.left()).round(),
        device(document.top()).round(),
    ];
    let x = |value: Pixels| device(value) - origin_x;
    let y = |value: Pixels| device(value) - origin_y;
    let outward = |bounds: Bounds<Pixels>| {
        [
            x(bounds.left()).floor() as i32,
            y(bounds.top()).floor() as i32,
            x(bounds.right()).ceil() as i32,
            y(bounds.bottom()).ceil() as i32,
        ]
    };
    let size = [
        (device(document.right()).round() - origin_x) as i32,
        (device(document.bottom()).round() - origin_y) as i32,
    ];
    let [width, height] = size;
    let mut cut = Vec::new();
    if visible != document {
        // `visible` is `document` intersected with the clip, kept as an
        // origin and a size, so an edge the clip left alone can come back an
        // f32 ulp off `document`'s: a side counts as clipped only when it
        // moved by more than a thousandth of a device pixel.
        let clipped = |shown: Pixels, edge: Pixels| (device(shown) - device(edge)).abs() > 1e-3;
        let shown_left = if clipped(visible.left(), document.left()) {
            x(visible.left()).ceil() as i32
        } else {
            0
        };
        let shown_top = if clipped(visible.top(), document.top()) {
            y(visible.top()).ceil() as i32
        } else {
            0
        };
        let shown_right = if clipped(visible.right(), document.right()) {
            x(visible.right()).floor() as i32
        } else {
            width
        };
        let shown_bottom = if clipped(visible.bottom(), document.bottom()) {
            y(visible.bottom()).floor() as i32
        } else {
            height
        };
        cut.extend([
            [0, 0, width, shown_top],
            [0, shown_bottom, width, height],
            [0, shown_top, shown_left, shown_bottom],
            [shown_right, shown_top, width, shown_bottom],
        ]);
    }
    // Within a thousandth of a device pixel, as for the clip above: the
    // island's own ground under the page has the page's bounds, which come
    // back an f32 ulp off them through the scene's scaled pixels.
    let holds = |overlay: &Bounds<Pixels>| {
        let at_most = |a: Pixels, b: Pixels| device(a) <= device(b) + 1e-3;
        at_most(overlay.left(), visible.left())
            && at_most(overlay.top(), visible.top())
            && at_most(visible.right(), overlay.right())
            && at_most(visible.bottom(), overlay.bottom())
    };
    let over = overlays
        .iter()
        .filter(|overlay| !(hosted && holds(overlay)))
        .map(|overlay| overlay.intersect(&visible))
        .filter(|overlay| !overlay.is_empty())
        .collect();
    cut.extend(merge_overlay_bounds(over).into_iter().map(outward));
    cut.retain(|[left, top, right, bottom]| left < right && top < bottom);
    (!cut.is_empty()).then_some((size, cut))
}

#[cfg(test)]
mod tests {
    use super::region;
    use gpui::{Bounds, point, px, size};

    fn bounds(x: f32, y: f32, width: f32, height: f32) -> Bounds<gpui::Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(width), px(height)))
    }

    #[test]
    fn a_page_with_nothing_over_it_keeps_no_region() {
        let page = bounds(100., 50., 400., 300.);
        assert_eq!(region(page, page, &[], false, 2.), None);
        // An overlay elsewhere in the window cuts nothing.
        assert_eq!(region(page, page, &[bounds(0., 0., 90., 40.)], false, 2.), None);
    }

    #[test]
    fn a_page_hosted_in_a_dialog_stands_above_the_dialog_under_its_close_button() {
        // Settings: the dimming backdrop over the window, the card, the
        // island's ground with the page's own bounds, a row of the card's
        // navigation beside the page, and the close button over its corner.
        let page = bounds(300., 100., 600., 500.);
        let overlays = [
            bounds(0., 0., 1200., 800.),
            bounds(100., 80., 820., 540.),
            page,
            bounds(110., 120., 180., 30.),
            bounds(860., 90., 30., 30.),
        ];
        assert_eq!(
            region(page, page, &overlays, true, 1.),
            Some(([600, 500], vec![[560, 0, 590, 20]]))
        );
        // The same page in the root view is hidden by the dialog over it.
        assert_eq!(
            region(page, page, &overlays, false, 1.),
            Some(([600, 500], vec![[0, 0, 600, 500]]))
        );
    }

    #[test]
    fn a_hosted_page_is_still_cut_by_an_overlay_over_part_of_it() {
        // A menu opened over the page, larger than the part it covers.
        let page = bounds(0., 0., 400., 300.);
        let menu = bounds(350., 250., 200., 200.);
        assert_eq!(
            region(page, page, &[menu], true, 1.),
            Some(([400, 300], vec![[350, 250, 400, 300]]))
        );
    }

    #[test]
    fn an_overlay_cuts_its_hole_rounded_outward_in_the_pages_device_pixels() {
        let page = bounds(100., 50., 400., 300.);
        let menu = bounds(150.3, 60.6, 100., 50.);
        assert_eq!(
            region(page, page, &[menu], false, 1.5),
            Some(([600, 450], vec![[75, 15, 226, 91]]))
        );
        // Only the part over the page.
        let edge = bounds(450., 300., 100., 100.);
        assert_eq!(
            region(page, page, &[edge], false, 1.),
            Some(([400, 300], vec![[350, 250, 400, 300]]))
        );
    }

    #[test]
    fn the_bands_outside_the_elements_clip_round_inward() {
        let page = bounds(0., 0., 100., 100.);
        let shown = bounds(10.4, 20.4, 50., 50.);
        assert_eq!(
            region(page, shown, &[], false, 1.),
            Some((
                [100, 100],
                vec![
                    [0, 0, 100, 21],
                    [0, 70, 100, 100],
                    [0, 21, 11, 70],
                    [60, 21, 100, 70],
                ]
            ))
        );
    }

    #[test]
    fn at_a_fractional_zoom_holes_are_measured_from_the_rounded_origin() {
        // At 1.25 the page's origin falls at 125.625 device pixels and the
        // child window is placed at 126, so holes are measured from 126.
        // Measured from 125.625, the menu's left edge would land at 62.
        let page = bounds(100.5, 0., 200.3, 100.);
        let menu = bounds(150.3, 10., 50., 20.);
        // 150.3 × 1.25 = 187.875, less 126 is 61.875: floor 61. Its right,
        // 200.3 × 1.25 = 250.375, less 126 is 124.375: ceil 125.
        assert_eq!(
            region(page, page, &[menu], false, 1.25),
            Some(([250, 125], vec![[61, 12, 125, 38]]))
        );
    }

    #[test]
    fn the_origin_rounds_as_device_rect_rounds_it() {
        // 519.6 × 1.25 is 649.49997 in f64, as `device_rect` places the
        // window, but 649.5 in f32, which would measure from 650 and leave
        // the menu's last device column over the page.
        let page = bounds(519.6, 0., 100., 100.);
        let menu = bounds(519.6, 10., 20., 20.);
        assert_eq!(
            region(page, page, &[menu], false, 1.25),
            Some(([125, 125], vec![[0, 12, 26, 38]]))
        );
    }

    #[test]
    fn a_side_the_clip_leaves_alone_cuts_nothing() {
        // Only the top is clipped; the left edge, at 125.375 device pixels
        // from a window placed at 125, keeps its column.
        let page = bounds(100.3, 0., 100., 100.);
        let shown = bounds(100.3, 10., 100., 90.);
        assert_eq!(
            region(page, shown, &[], false, 1.25),
            Some(([125, 125], vec![[0, 0, 125, 13]]))
        );
    }

    #[test]
    fn an_unclipped_bottom_an_ulp_off_after_intersect_cuts_nothing() {
        // The clip trims the top far from the bottom, and the intersection's
        // bottom comes back as 746.32007 against the page's 746.32.
        let page = bounds(0., 0., 100., 746.32);
        let shown = page.intersect(&bounds(0., 6.4664, 100., 1000.));
        assert_eq!(
            region(page, shown, &[], false, 1.25),
            Some(([125, 933], vec![[0, 0, 125, 9]]))
        );
    }

    #[test]
    fn a_resized_page_under_the_same_holes_needs_a_new_region() {
        let menu = bounds(20., 20., 40., 40.);
        let before = region(
            bounds(0., 0., 200., 200.),
            bounds(0., 0., 200., 200.),
            &[menu],
            false,
            2.,
        );
        let after = region(
            bounds(0., 0., 300., 260.),
            bounds(0., 0., 300., 260.),
            &[menu],
            false,
            2.,
        );
        assert_eq!(
            before.as_ref().map(|(_, cut)| cut),
            after.as_ref().map(|(_, cut)| cut)
        );
        assert_ne!(before, after);
        assert_eq!(after.map(|(size, _)| size), Some([600, 520]));
    }
}
