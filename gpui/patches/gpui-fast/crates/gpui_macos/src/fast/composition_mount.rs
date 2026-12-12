//! Mounting a changed composition order without taking the views that keep
//! their place out of the window.
//!
//! AppKit forgets a view's mouse tracking when the view leaves its window: a
//! drag pressed in a webview page stops reaching the page, its later drags
//! and its release going nowhere, so the page's drag never ends. Detaching
//! every surface's view to mount them all again in order did that whenever
//! any surface came or went, such as a page built ahead in the same window
//! while a table border in another page was being dragged. A view now leaves
//! the window only when the views staying under its parent change their
//! order, or when it moves to another parent.

/// Where a view goes among its parent's subviews, which AppKit keeps bottom
/// to top.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Place {
    /// Above every subview (`addSubview:`).
    Top,
    /// Directly under this subview (`addSubview:positioned:relativeTo:`).
    Below(usize),
}

/// A view to mount under `parent` at `place`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Insertion {
    pub(super) view: usize,
    pub(super) parent: usize,
    pub(super) place: Place,
}

/// The insertions, in the order to make them, that put `order`'s views (each
/// with its parent, bottom to top) under their parents in that order, given
/// `subviews`, a parent's subviews as they stand, bottom to top. `None` when
/// views already under a parent stand there in another order than
/// `order`'s: only taking them out and mounting them again reorders them.
///
/// Subviews that are not in `order` (a page's own view inside its surface's,
/// a surface that left and whose owner has yet to remove it) stay where they
/// are and are no neighbour to place against.
pub(super) fn plan(
    order: &[(usize, usize)],
    mut subviews: impl FnMut(usize) -> Vec<usize>,
) -> Option<Vec<Insertion>> {
    let mut parents = Vec::new();
    for &(_, parent) in order {
        if !parents.contains(&parent) {
            parents.push(parent);
        }
    }
    let mut insertions = Vec::new();
    for parent in parents {
        let wanted = order
            .iter()
            .filter(|(_, of)| *of == parent)
            .map(|(view, _)| *view)
            .collect::<Vec<_>>();
        let standing = subviews(parent)
            .into_iter()
            .filter(|view| wanted.contains(view))
            .collect::<Vec<_>>();
        let kept = wanted
            .iter()
            .copied()
            .filter(|view| standing.contains(view))
            .collect::<Vec<_>>();
        if kept != standing {
            return None;
        }
        // From the top down, each missing view goes directly under the view
        // after it in the order, which is in place by then; the last one goes
        // on top, as mounting everything in order put it.
        let mut above = None;
        for &view in wanted.iter().rev() {
            if !standing.contains(&view) {
                insertions.push(Insertion {
                    view,
                    parent,
                    place: above.map_or(Place::Top, Place::Below),
                });
            }
            above = Some(view);
        }
    }
    Some(insertions)
}

#[cfg(test)]
mod tests {
    use super::{Insertion, Place, plan};

    /// Two parents, as the window's view and a native surface's view holding
    /// child surfaces are.
    const PARENTS: [usize; 2] = [100, 200];
    /// A subview no surface owns, such as a page's own view inside its
    /// surface's view.
    const LOOSE: usize = 50;

    /// Each parent's subviews, bottom to top, under AppKit's rules: a view is
    /// under one parent at most, and mounting it takes it from the last.
    #[derive(Clone, Debug)]
    struct Views(Vec<(usize, Vec<usize>)>);

    impl Views {
        fn of(&self, parent: usize) -> Vec<usize> {
            self.0
                .iter()
                .find(|(of, _)| *of == parent)
                .map(|(_, views)| views.clone())
                .unwrap_or_default()
        }

        fn take_out(&mut self, view: usize) {
            for (_, views) in &mut self.0 {
                views.retain(|standing| *standing != view);
            }
        }

        fn mount(&mut self, insertion: Insertion) {
            self.take_out(insertion.view);
            let views = &mut self
                .0
                .iter_mut()
                .find(|(of, _)| *of == insertion.parent)
                .expect("a parent of the window")
                .1;
            match insertion.place {
                Place::Top => views.push(insertion.view),
                Place::Below(above) => {
                    let at = views
                        .iter()
                        .position(|view| *view == above)
                        .expect("the view to go under is mounted");
                    views.insert(at, insertion.view);
                }
            }
        }
    }

    /// Every way to put `items` under the two parents, each parent's views
    /// in every order, with some items under neither.
    fn arrangements(items: &[usize]) -> Vec<Views> {
        let mut all = Vec::new();
        for placed in subsets(items) {
            for sequence in permutations(&placed) {
                for cut in 0..=sequence.len() {
                    all.push(Views(vec![
                        (PARENTS[0], sequence[..cut].to_vec()),
                        (PARENTS[1], sequence[cut..].to_vec()),
                    ]));
                }
            }
        }
        all
    }

    /// Every composition order of some of `views`, each view under either
    /// parent.
    fn orders(views: &[usize]) -> Vec<Vec<(usize, usize)>> {
        let mut all = Vec::new();
        for chosen in subsets(views) {
            for sequence in permutations(&chosen) {
                for parents in 0..1usize << sequence.len() {
                    all.push(
                        sequence
                            .iter()
                            .enumerate()
                            .map(|(index, view)| (*view, PARENTS[(parents >> index) & 1]))
                            .collect(),
                    );
                }
            }
        }
        all
    }

    fn subsets(items: &[usize]) -> Vec<Vec<usize>> {
        (0..1usize << items.len())
            .map(|mask| {
                (0..items.len())
                    .filter(|index| mask >> index & 1 == 1)
                    .map(|index| items[index])
                    .collect()
            })
            .collect()
    }

    fn permutations(items: &[usize]) -> Vec<Vec<usize>> {
        if items.is_empty() {
            return vec![Vec::new()];
        }
        let mut all = Vec::new();
        for (index, first) in items.iter().enumerate() {
            let mut rest = items.to_vec();
            rest.remove(index);
            for mut tail in permutations(&rest) {
                tail.insert(0, *first);
                all.push(tail);
            }
        }
        all
    }

    /// Whether two views under a parent, both to stay under it, stand in the
    /// opposite order to the order's: the case only a remount can fix.
    fn crossed(order: &[(usize, usize)], views: &Views) -> bool {
        PARENTS.iter().any(|&parent| {
            let standing = views.of(parent);
            let rank = |view: usize| {
                order
                    .iter()
                    .filter(|(_, of)| *of == parent)
                    .position(|(wanted, _)| *wanted == view)
            };
            standing.iter().enumerate().any(|(low, lower)| {
                standing[low + 1..].iter().any(
                    |upper| matches!((rank(*lower), rank(*upper)), (Some(a), Some(b)) if a > b),
                )
            })
        })
    }

    /// The rule: once mounted, the views under each parent stand in the
    /// composition's order, and a view already under its parent in that order
    /// is not taken out of the window. Checked for every arrangement of four
    /// surface views and one loose view under two parents, against every
    /// composition order of the four.
    #[test]
    fn every_order_mounts_without_moving_views_in_place() {
        let surfaces = [1, 2, 3, 4];
        let mut items = surfaces.to_vec();
        items.push(LOOSE);
        let (arrangements, orders) = (arrangements(&items), orders(&surfaces));
        let mut cases = 0;
        for before in &arrangements {
            for order in &orders {
                cases += 1;
                let planned = plan(order, |parent| before.of(parent));
                let Some(insertions) = planned else {
                    assert!(
                        crossed(order, before),
                        "remounted with nothing crossed: {before:?} to {order:?}"
                    );
                    continue;
                };
                assert!(
                    !crossed(order, before),
                    "no remount with views crossed: {before:?} to {order:?}"
                );
                let mut after = before.clone();
                for insertion in &insertions {
                    assert!(
                        !before.of(insertion.parent).contains(&insertion.view),
                        "{insertion:?} moves a view already under its parent: {before:?} to {order:?}"
                    );
                    after.mount(*insertion);
                }
                for parent in PARENTS {
                    let wanted = order
                        .iter()
                        .filter(|(_, of)| *of == parent)
                        .map(|(view, _)| *view)
                        .collect::<Vec<_>>();
                    let mounted = after
                        .of(parent)
                        .into_iter()
                        .filter(|view| wanted.contains(view))
                        .collect::<Vec<_>>();
                    assert_eq!(mounted, wanted, "{before:?} to {order:?}: {insertions:?}");
                }
                // The last surface of a parent is above its loose view, as
                // mounting everything again in order puts it.
                for parent in PARENTS {
                    let views = after.of(parent);
                    let (Some(loose), Some(&(last, _))) = (
                        views.iter().position(|view| *view == LOOSE),
                        order.iter().rev().find(|(_, of)| *of == parent),
                    ) else {
                        continue;
                    };
                    let inserted = insertions.iter().any(|insertion| insertion.view == last);
                    if inserted {
                        assert!(
                            views.iter().position(|view| *view == last) > Some(loose),
                            "{before:?} to {order:?}: {insertions:?}"
                        );
                    }
                }
            }
        }
        // 1,631 arrangements of five views under two parents, 633 orders of
        // up to four surfaces each under either parent.
        assert_eq!(cases, 1_631 * 633);
    }
}
