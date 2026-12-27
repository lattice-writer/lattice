use super::*;

/// A fixed-seed generator: the same cases every run.
struct Seeded(u64);

impl Seeded {
    fn below(&mut self, end: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % end
    }

    fn pane(&mut self) -> Pane {
        [Pane::Source(1), Pane::Source(2), Pane::Pdf][self.below(3) as usize]
    }
}

/// The task's acceptance: the pane that follows never leads. Each scroll here
/// has a cause the generator knows: the reader's hand, or the program writing
/// the pane (the following itself, a jump, a search, a rebuild). The reports
/// go in as the two views say them, `Report` by `Report`, at any spacing and
/// with no look at the rule inside. A property test, because the cases are
/// orders of events without end, which no list of them covers.
#[test]
fn the_follower_never_leads() {
    let mut random = Seeded(0x9E37_79B9_7F4A_7C15);
    let start = Instant::now();
    let (mut by_hand, mut by_program) = (0, 0);
    for case in 0..2000 {
        let mut follow = Follow::default();
        let mut now = start;
        // The pane the reader's hand last reached with nothing after it that
        // ends a hand.
        let mut holder = None;
        for step in 0..200 {
            now += Duration::from_millis(random.below(90));
            let pane = random.pane();
            let scrolled = Report::Scrolled { autoscroll: false, at: now };
            match random.below(6) {
                0 => {
                    follow.hear(pane, Report::Hand(Hand::Pointer, now));
                    assert!(follow.hear(pane, scrolled), "case {case}.{step}: hand ignored");
                    holder = Some(pane);
                    by_hand += 1;
                }
                1 => {
                    follow.hear(pane, Report::Press);
                    holder = None;
                }
                2 => {
                    follow.hear(pane, Report::Wrote);
                    assert!(!follow.hear(pane, scrolled), "case {case}.{step}: a write led");
                    holder = holder.filter(|held| *held != pane);
                    by_program += 1;
                }
                // A report arriving late, from a pane the hand is not on.
                _ => {
                    if holder != Some(pane) {
                        assert!(!follow.hear(pane, scrolled), "case {case}.{step}: led late");
                        by_program += 1;
                    }
                }
            }
        }
    }
    // Both causes came up often enough to mean something.
    assert!(by_hand > 10_000 && by_program > 10_000, "{by_hand} {by_program}");
}

/// The plan's rules: a hand holds for 160 ms, ends with its input, and leads
/// a caret's scroll only by a key.
#[test]
fn a_hand_holds_for_its_own_input_only() {
    let now = Instant::now();
    let ms = Duration::from_millis;
    let scrolled = |autoscroll, after| Report::Scrolled { autoscroll, at: now + ms(after) };
    let pane = Pane::Source(1);
    let mut follow = Follow::default();
    follow.hear(pane, Report::Hand(Hand::Pointer, now));
    assert!(follow.hear(pane, scrolled(false, 160)));
    assert!(!follow.hear(pane, scrolled(false, 161)));
    assert!(!follow.hear(pane, scrolled(true, 0)));
    follow.hear(pane, Report::Hand(Hand::Key, now));
    assert!(follow.hear(pane, scrolled(true, 0)));
    // An older input's end does not take the hand a newer one gave.
    follow.hear(pane, Report::Hand(Hand::Key, now + ms(20)));
    follow.hear(pane, Report::Lapsed(now));
    assert!(follow.hear(pane, scrolled(true, 30)));
    follow.hear(pane, Report::Lapsed(now + ms(20)));
    assert!(!follow.hear(pane, scrolled(true, 30)));
}

/// The plan's rule for uncompiled edits: of two equal lines, the buffer's
/// record says which was typed.
#[test]
fn a_typed_line_equal_to_its_neighbour_is_told_apart_by_the_edit() {
    // "A\nA\n" with a third "A" typed at the head, then at the tail.
    let (two, three) = ("A\nA\n", "A\nA\nA\n");
    let head = Carry::from_edits([((0, 0)..(0, 0), (0, 0)..(1, 0))], two, three);
    assert_eq!(head.to_current(0.0), 1.0);
    let tail = Carry::from_edits([((2, 0)..(2, 0), (2, 0)..(3, 0))], two, three);
    assert_eq!(tail.to_current(0.0), 0.0);
    // Deleting the first of them leaves the second where the first was.
    let cut = Carry::from_edits([((0, 0)..(1, 0), (0, 0)..(0, 0))], two, "A\n");
    assert_eq!(cut.to_compiled(0.0), 1.0);
    // Typing within a line keeps its number and its neighbours'.
    let within = Carry::from_edits([((1, 1)..(1, 1), (1, 1)..(1, 4))], two, "A\nAxyz\n");
    assert_eq!(within.to_current(2.5), 2.5);
    assert_eq!(within.to_current(1.5), 1.5);
}

/// The same rule at a line's end: lines pasted after it, or cut from there,
/// leave the line itself and the place within it where they were.
#[test]
fn lines_pasted_after_a_line_leave_it_where_it_was() {
    let (two, five) = ("A\nB", "A\nX\nY\nZ\nB");
    let pasted = Carry::from_edits([((0, 1)..(0, 1), (0, 1)..(3, 1))], two, five);
    assert_eq!(pasted.to_current(0.5), 0.5);
    assert_eq!(pasted.to_current(1.5), 4.5);
    assert_eq!(pasted.to_compiled(0.5), 0.5);
    let cut = Carry::from_edits([((0, 1)..(3, 1), (0, 1)..(0, 1))], five, two);
    assert_eq!(cut.to_compiled(0.5), 0.5);
    assert_eq!(cut.to_compiled(1.5), 4.5);
    assert_eq!(cut.to_current(0.5), 0.5);
}

/// The plan's rule that a jump or a search never leads, even when the reader's
/// hand is on the pane before the next frame shows it: each pane here moves by
/// a write of the program or by the reader's input, at any spacing against the
/// frames, a new table or a hidden pane among them, and only input that moved
/// it may lead. The cases are interleavings, so they are drawn, not listed.
#[test]
fn only_what_the_input_moved_is_the_hands() {
    let mut random = Seeded(0x6C07_8965_D5A3_17B1);
    let now = Instant::now();
    let (mut led, mut kept) = (0, 0);
    for case in 0..2000 {
        let mut follow = Follow::default();
        let mut place = Place::default();
        let mut offset = 0.0;
        for step in 0..200 {
            match random.below(5) {
                // A jump, a search or the following writes; no frame yet.
                0 => {
                    offset += 1.0 + random.below(900) as f64;
                    follow.hear(Pane::Pdf, Report::Wrote);
                }
                // A frame: whatever moved, nobody's hand is on it.
                1 => {
                    let moved = place.moved(offset);
                    let report = Report::Scrolled { autoscroll: false, at: now };
                    assert!(!moved || !follow.hear(Pane::Pdf, report), "case {case}.{step}");
                }
                // A new table, a hidden pane.
                2 => follow = Follow::default(),
                // Input, as the viewer takes it.
                _ => {
                    place.before_input(offset);
                    let by = [0.0, 40.0, 300.0][random.below(3) as usize];
                    offset += by;
                    let mut leads = false;
                    for report in place.input(Hand::Pointer, offset, now).into_iter().flatten() {
                        leads |= follow.hear(Pane::Pdf, report);
                    }
                    assert_eq!(leads, by > 0.0, "case {case}.{step}: moved by {by}");
                    if leads {
                        led += 1
                    } else {
                        kept += 1
                    }
                }
            }
        }
    }
    assert!(led > 10_000 && kept > 10_000, "{led} {kept}");
}

#[test]
fn line_endings_alone_move_nothing() {
    let carry = Carry::new("a\r\nb\r\nc\r\n", "a\nnew\nb\nc\n");
    assert_eq!(carry.to_current(1.0), 2.0);
}

const PAPER: &str =
    include_str!("../../../tests/fixtures/synctex-sparse-routing/sections/method.tex");

/// Lines edited since the compile are carried: every line left alone answers
/// with its compiled line, both ways, and the carrying never runs backwards.
#[test]
fn lines_left_alone_keep_their_compiled_numbers() {
    // Each line once, so a kept line has one line it can be.
    let mut seen = std::collections::HashSet::new();
    let compiled: Vec<&str> = PAPER.lines().filter(|line| seen.insert(*line)).collect();
    let mut random = Seeded(0x2545_F491_4F6C_DD1D);
    for case in 0..2000 {
        let mut current: Vec<(Option<usize>, String)> = compiled
            .iter()
            .enumerate()
            .map(|(number, line)| (Some(number), line.to_string()))
            .collect();
        for edit in 0..random.below(8) {
            let at = random.below(current.len() as u64 + 1) as usize;
            let count = 1 + random.below(6) as usize;
            if random.below(2) == 0 {
                for new in 0..count {
                    current.insert(at, (None, format!("Typed line {case}.{edit}.{new}.")));
                }
            } else {
                current.drain(at..(at + count).min(current.len()));
            }
        }
        let text = |lines: &mut dyn Iterator<Item = &str>| -> String {
            lines.map(|line| format!("{line}\n")).collect()
        };
        let carry = Carry::new(
            &text(&mut compiled.iter().copied()),
            &text(&mut current.iter().map(|line| line.1.as_str())),
        );
        for (now, (then, _)) in current.iter().enumerate() {
            let Some(then) = *then else { continue };
            assert_eq!(carry.to_compiled(now as f64 + 0.5), then as f64 + 0.5, "case {case}");
            assert_eq!(carry.to_current(then as f64 + 0.5), now as f64 + 0.5, "case {case}");
        }
        let mut last = 0.0;
        for quarter in 0..=current.len() * 4 {
            let then = carry.to_compiled(quarter as f64 / 4.0);
            assert!(then >= last && then <= compiled.len() as f64, "case {case}: {last} {then}");
            last = then;
        }
    }
}

/// Two pages side by side are read left then right: the rows of a spread
/// sheet answer both ways without running backwards.
#[test]
fn a_sheet_reads_its_pages_in_turn() {
    // US Letter at scale 1 with a 10 pt gap: page 1 alone, then 2 and 3
    // side by side.
    let sheet = Sheet(vec![
        SheetRow { read: (0.0, 802.0), sheet: (0.0, 802.0) },
        SheetRow { read: (802.0, 2406.0), sheet: (802.0, 1604.0) },
    ]);
    // The top of page 3 is halfway down its row.
    assert_eq!(sheet.height_of(1604.0), Some(1203.0));
    assert_eq!(sheet.read_at(1203.0), Some(1604.0));
    let mut random = Seeded(0x9E37_79B9_7F4A_7C15);
    let mut reads: Vec<f64> = (0..2000).map(|_| random.below(2406) as f64).collect();
    reads.sort_by(f64::total_cmp);
    let mut last = 0.0;
    for read in reads {
        let height = sheet.height_of(read).unwrap();
        assert!(height >= last);
        assert!((sheet.read_at(height).unwrap() - read).abs() < 1e-9);
        last = height;
    }
}

/// The plan's numbers: a step longer than an eighth of the view is eased over
/// 70 ms, and not at all with reduced motion.
#[test]
fn only_a_long_step_is_eased_and_never_with_reduced_motion() {
    let start = Instant::now();
    let ms = Duration::from_millis;
    assert!(Glide::new(100.0, 200.0, 800.0, false, start).is_none());
    assert!(Glide::new(100.0, 201.0, 800.0, false, start).is_some());
    assert!(Glide::new(100.0, 900.0, 800.0, true, start).is_none());
    let glide = Glide::new(100.0, 900.0, 800.0, false, start).expect("a glide");
    let (halfway, done) = glide.at(start + ms(35));
    assert!(!done && halfway > 500.0 && halfway < 900.0, "{halfway}");
    assert!(!glide.at(start + ms(69)).1);
    assert_eq!(glide.at(start + ms(70)), (900.0, true));
}
