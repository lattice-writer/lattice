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
        [Pane::Source, Pane::Pdf][self.below(2) as usize]
    }
}

/// The task's acceptance: the pane that follows never leads. The reader's
/// touches and presses on either pane are mixed, at any spacing, with scroll
/// reports of either: a follower's write, a jump, a search or a rebuild look
/// no different from any other report.
#[test]
fn the_follower_never_leads() {
    let mut random = Seeded(0x9E37_79B9_7F4A_7C15);
    let start = Instant::now();
    let mut led = [0; 2];
    for case in 0..2000 {
        let mut follow = Follow::default();
        let mut now = start;
        // The pane the hand is on, and when it last moved it.
        let mut hand: Option<(Pane, Instant)> = None;
        for step in 0..200 {
            now += Duration::from_millis(random.below(90));
            match random.below(5) {
                0 => {
                    let pane = random.pane();
                    let kind = [Hand::Pointer, Hand::Key][random.below(2) as usize];
                    follow.touch(pane, kind, now);
                    hand = Some((pane, now));
                    assert!(follow.scrolled(pane, false, now), "case {case}.{step}: hand ignored");
                }
                1 => {
                    follow.press();
                    hand = None;
                }
                _ => {
                    let pane = random.pane();
                    let leads = follow.scrolled(pane, random.below(2) == 0, now);
                    let under_hand = hand
                        .is_some_and(|(on, at)| on == pane && now.duration_since(at) <= HAND_HOLDS);
                    assert!(under_hand || !leads, "case {case}.{step}: the follower led");
                    led[usize::from(leads)] += 1;
                }
            }
        }
    }
    // Both answers came up often enough to mean something.
    assert!(led[0] > 10_000 && led[1] > 10_000, "{led:?}");
}

#[test]
fn a_caret_scroll_leads_only_after_a_key() {
    let mut follow = Follow::default();
    let now = Instant::now();
    follow.touch(Pane::Source, Hand::Pointer, now);
    assert!(!follow.scrolled(Pane::Source, true, now));
    follow.touch(Pane::Source, Hand::Key, now);
    assert!(follow.scrolled(Pane::Source, true, now));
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

#[test]
fn only_a_long_step_is_eased_and_never_with_reduced_motion() {
    let start = Instant::now();
    assert!(Glide::new(100.0, 180.0, 800.0, false, start).is_none());
    assert!(Glide::new(100.0, 900.0, 800.0, true, start).is_none());
    let glide = Glide::new(100.0, 900.0, 800.0, false, start).expect("a glide");
    let (halfway, done) = glide.at(start + GLIDE / 2);
    assert!(!done && halfway > 500.0 && halfway < 900.0, "{halfway}");
    assert_eq!(glide.at(start + GLIDE), (900.0, true));
}
