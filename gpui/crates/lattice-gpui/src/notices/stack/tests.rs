use super::*;

#[test]
fn the_pile_shows_two_slivers_and_hides_the_fourth() {
    let heights = [60., 80., 40., 50.];
    let front = place(0, &heights, false);
    assert_eq!(
        (front.inward, front.scale, front.opacity, front.content),
        (0., 1., 1., 1.)
    );
    let second = place(1, &heights, false);
    assert_eq!(second.inward, PEEK);
    assert!((second.scale - 0.95).abs() < 1e-6);
    // Every card takes the front card's height.
    assert_eq!(second.height, 60.);
    assert_eq!(second.content, 0.);
    assert_eq!(place(2, &heights, false).opacity, 1.);
    assert_eq!(place(3, &heights, false).opacity, 0.);
    assert!((place(3, &heights, false).scale - 0.85).abs() < 1e-6);
    assert_eq!(extent(&heights, false), 60. + 2. * PEEK);
}

#[test]
fn fanned_out_every_card_stands_at_its_own_height_one_gap_apart() {
    let heights = [60., 80., 40.];
    let third = place(2, &heights, true);
    assert_eq!(third.inward, 60. + 80. + 2. * GAP);
    assert_eq!((third.scale, third.height, third.content), (1., 40., 1.));
    assert_eq!(extent(&heights, true), 180. + 2. * GAP);
}

fn card_pulled_toward_the_edge(pull: f32, now: Instant) -> Shown {
    let mut look = Look::arriving(now);
    look.inward.jump(PEEK, now);
    look.height.jump(60., now);
    look.opacity.jump(1., now);
    look.scale.jump(1., now);
    look.drag.jump(-pull, now);
    Shown {
        id: 0,
        notice: super::super::Notice::new(lattice_ui::components::ToastLevel::Info, "t"),
        key: "t".into(),
        clock: None,
        look,
    }
}

#[test]
fn an_edge_swipe_leaves_from_where_the_card_is_drawn() {
    let now = Instant::now();
    let leaving = Leaving::new(
        card_pulled_toward_the_edge(50., now),
        0,
        Some(SwipeDirection::Edge),
        now,
        false,
    );
    let look = &leaving.shown.look;
    assert_eq!(look.inward.value(now) + look.drag.value(now), PEEK - 50.);
}

#[test]
fn under_reduced_motion_a_leaving_card_lands_at_once_and_only_fades() {
    let now = Instant::now();
    let leaving = Leaving::new(card_pulled_toward_the_edge(0., now), 0, None, now, true);
    let look = &leaving.shown.look;
    assert_eq!((look.inward.value(now), look.right.value(now)), (-24., 0.));
    assert!((look.scale.value(now) - 0.96).abs() < 1e-6);
    assert!(!look.inward.is_running(now) && !look.scale.is_running(now));
    assert!(look.opacity.is_running(now));
}

#[test]
fn a_pull_the_card_may_not_travel_is_damped() {
    assert_eq!(damp(16.), 4.);
    assert_eq!(damp(-25.), -5.);
}

/// Another window's question neither shows here nor keeps the keyboard in an
/// otherwise empty stack.
#[test]
fn a_card_for_another_window_leaves_this_windows_stack_empty() {
    let (own, other) = (gpui::WindowId::from(1), gpui::WindowId::from(2));
    let mut card = card_pulled_toward_the_edge(0., Instant::now());
    card.notice = card.notice.only_in(other);
    let cards = [card];
    assert!(!any_shows_in(&cards, own));
    assert!(any_shows_in(&cards, other));
}
