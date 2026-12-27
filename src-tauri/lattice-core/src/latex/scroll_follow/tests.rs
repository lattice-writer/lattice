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

fn other(pane: Pane) -> Pane {
    match pane {
        Pane::Source => Pane::Pdf,
        Pane::Pdf => Pane::Source,
    }
}

/// The task's acceptance: the pane that follows never leads. Panes are driven
/// in a closed loop, a follow write's scroll report arriving late, among the
/// reader's touches on either pane.
#[test]
fn the_follower_never_leads() {
    let mut random = Seeded(0x9E37_79B9_7F4A_7C15);
    let start = Instant::now();
    for case in 0..2000 {
        let mut follow = Follow::default();
        let mut now = start;
        let mut touched: Option<(Pane, Instant)> = None;
        let mut reports: Vec<(Pane, f64)> = Vec::new();
        for step in 0..200 {
            now += Duration::from_millis(random.below(90));
            match random.below(3) {
                0 => {
                    let pane = random.pane();
                    let hand = [Hand::Pointer, Hand::Key][random.below(2) as usize];
                    follow.touch(pane, hand, now);
                    touched = Some((pane, now));
                    // The hand moved the pane: its own report.
                    let position = 1000.0 + f64::from(step) * 3.0;
                    let leads = follow.scrolled(pane, position, false, now);
                    assert!(leads, "case {case}.{step}: the pane under the hand did not lead");
                    let written = f64::from(step) * 3.0 + 1.0;
                    follow.wrote(other(pane), written);
                    reports.push((other(pane), written));
                }
                1 if !reports.is_empty() => {
                    let (pane, position) =
                        reports.remove(random.below(reports.len() as u64) as usize);
                    let autoscroll = random.below(2) == 0;
                    let leads = follow.scrolled(pane, position, autoscroll, now);
                    // A later write may have replaced this one; either way the
                    // pane leads only if the hand is on it now.
                    let under_hand = touched.is_some_and(|(touched, at)| {
                        touched == pane && now.duration_since(at) <= HAND_HOLDS
                    });
                    assert!(under_hand || !leads, "case {case}.{step}: the follower led");
                }
                _ => {
                    // A jump, a search, a rebuild: nothing touched the pane.
                    let pane = random.pane();
                    let leads = follow.scrolled(pane, 5000.0 + f64::from(step), true, now);
                    let by_key = touched.is_some_and(|(touched, at)| {
                        touched == pane && now.duration_since(at) <= HAND_HOLDS
                    });
                    assert!(by_key || !leads, "case {case}.{step}: a jump led");
                }
            }
        }
    }
}

#[test]
fn a_report_of_where_the_following_put_a_pane_never_leads() {
    let mut follow = Follow::default();
    let now = Instant::now();
    follow.wrote(Pane::Pdf, 420.0);
    follow.touch(Pane::Pdf, Hand::Pointer, now);
    assert!(!follow.scrolled(Pane::Pdf, 420.0, false, now));
    assert!(follow.scrolled(Pane::Pdf, 470.0, false, now));
}

#[test]
fn a_caret_scroll_leads_only_after_a_key() {
    let mut follow = Follow::default();
    let now = Instant::now();
    follow.touch(Pane::Source, Hand::Pointer, now);
    assert!(!follow.scrolled(Pane::Source, 10.0, true, now));
    follow.touch(Pane::Source, Hand::Key, now);
    assert!(follow.scrolled(Pane::Source, 20.0, true, now));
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
