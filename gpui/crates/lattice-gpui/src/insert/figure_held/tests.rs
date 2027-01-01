//! The intent: a figure write that a draft or a read-only role held back is
//! made once it can be, without waiting for the drawing to change again, and
//! never while the write entry refuses it.

use std::path::{Path, PathBuf};

use lattice_editor::write::{ReadOnly, Writer, decide};

use super::*;

const PROJECT: &str = "/figure-held";
const FILES: [&str; 4] = [
    "/figure-held/main.tex",
    "/figure-held/slides.tex",
    "/figure-held/figures/a.pdf",
    "/figure-held/figures/a.pdf_tex",
];
/// The roots that include the entry, and the drawing's outputs.
const MAIN: usize = 0;
const SLIDES: usize = 1;
const PDF_TEX: usize = 3;

#[derive(Clone, Copy, Debug)]
enum Event {
    Draft(usize),
    DraftEnds,
    ViewerRole,
    Repair,
    Writable,
    /// Everything lifts and the shell has not heard yet: the next save can
    /// arrive before the retry.
    LiftedUnheard,
    EntrySaved,
    DrawingSaved,
}

#[derive(Default)]
struct World {
    drafted: Option<usize>,
    read_only: ReadOnly,
    /// Which files still owe a write.
    owed: [bool; 4],
    held: Held,
}

fn drawing() -> Job {
    Job::Drawing {
        path: "figures/a.svg".into(),
        unattended: true,
    }
}

fn paths(files: &[usize]) -> Vec<PathBuf> {
    files.iter().map(|&file| FILES[file].into()).collect()
}

/// The real write entry's answer, as `permit_files` asks it.
fn allows(drafted: Option<usize>, read_only: &ReadOnly, files: &[PathBuf]) -> bool {
    let touches = |other: &Path| files.iter().any(|file| file == other);
    let drafted = drafted.map(|file| Path::new(FILES[file]));
    decide(
        Writer::You,
        drafted.into_iter().filter(|file| touches(file)),
        read_only,
        false,
        Path::new(PROJECT),
        &touches,
    )
    .is_ok()
}

impl World {
    /// Stated from the intent: a draft holds its file, a viewer the main
    /// document, a repair everything.
    fn writable(&self, file: usize) -> bool {
        self.drafted != Some(file)
            && match self.read_only {
                ReadOnly::No => true,
                ReadOnly::All => false,
                ReadOnly::Files(_) => file != MAIN,
            }
    }

    fn write(&mut self, file: usize, trace: &[Event]) {
        assert!(self.writable(file), "written while held: {trace:?}");
        self.owed[file] = false;
    }

    /// One run of `job`, holding what is refused, as the shell runs it.
    fn run(&mut self, job: Job, trace: &[Event]) {
        let sets: Vec<Vec<usize>> = match job {
            Job::Entry(_) => vec![vec![MAIN], vec![SLIDES]],
            Job::Drawing { .. } => vec![vec![2, PDF_TEX]],
        };
        let mut refused = Vec::new();
        for set in sets {
            // A root already complete has nothing to add.
            if !set.iter().any(|&file| self.owed[file]) {
                continue;
            }
            if allows(self.drafted, &self.read_only, &paths(&set)) {
                set.iter().for_each(|&file| self.write(file, trace));
            } else {
                refused.push(paths(&set));
            }
        }
        self.held.keep(job, refused);
    }

    fn step(&mut self, event: Event, trace: &[Event]) {
        let entry = Job::Entry("figures/a.tex".into());
        match event {
            Event::Draft(file) => self.drafted = Some(file),
            Event::DraftEnds => self.drafted = None,
            Event::ViewerRole => self.read_only = ReadOnly::Files(paths(&[MAIN])),
            Event::Repair => self.read_only = ReadOnly::All,
            Event::Writable => self.read_only = ReadOnly::No,
            Event::LiftedUnheard => {
                self.drafted = None;
                self.read_only = ReadOnly::No;
                return;
            }
            Event::EntrySaved => {
                self.owed[MAIN] = true;
                self.owed[SLIDES] = true;
                self.run(entry, trace);
            }
            Event::DrawingSaved => {
                self.owed[2] = true;
                self.owed[PDF_TEX] = true;
                self.run(drawing(), trace);
            }
        }
        // The shell retries whenever what may be written changes.
        let (drafted, read_only) = (self.drafted, self.read_only.clone());
        for job in self.held.due(|files| allows(drafted, &read_only, files)) {
            let owed = match job {
                Job::Entry(_) => self.owed[MAIN] || self.owed[SLIDES],
                Job::Drawing { .. } => self.owed[2],
            };
            assert!(owed, "ran {job:?} with nothing owed: {trace:?}");
            self.run(job, trace);
        }
    }
}

/// Every order of up to six drafts, roles, repairs and saves.
#[test]
fn held_writes_are_made_as_soon_as_they_may_be_and_never_before() {
    let events = [
        Event::Draft(MAIN),
        Event::Draft(SLIDES),
        Event::Draft(PDF_TEX),
        Event::DraftEnds,
        Event::ViewerRole,
        Event::Repair,
        Event::Writable,
        Event::LiftedUnheard,
        Event::EntrySaved,
        Event::DrawingSaved,
    ];
    let depth = 6;
    for code in 0..events.len().pow(depth) {
        let trace: Vec<Event> = (0..depth)
            .map(|place| events[code / events.len().pow(place) % events.len()])
            .collect();
        let mut world = World::default();
        for (ix, &event) in trace.iter().enumerate() {
            let seen = &trace[..=ix];
            world.step(event, seen);
            // Nothing is due until the shell hears of it.
            if matches!(event, Event::LiftedUnheard) {
                continue;
            }
            // Both of the drawing's outputs are written together.
            let drawing = world.writable(2) && world.writable(PDF_TEX);
            for (file, writable) in [
                (MAIN, world.writable(MAIN)),
                (SLIDES, world.writable(SLIDES)),
                (2, drawing),
                (PDF_TEX, drawing),
            ] {
                assert!(
                    !(world.owed[file] && writable),
                    "{} still owed: {seen:?}",
                    FILES[file]
                );
            }
        }
    }
}
