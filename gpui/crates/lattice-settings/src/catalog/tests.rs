//! The rules that must hold in every case, checked on the real code with a
//! fixed seed: a setting only the writer changes is never changed, and
//! refuses its whole call; a change taken back with nobody writing in
//! between leaves `settings.json` byte for byte; taking a change back keeps
//! what the writer chose since; every setting is in the catalog or excluded
//! with why.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::*;
use crate::{
    USER_SET_KEY, file_in,
    interface::{Actor, Interface},
    read, write,
};

const SEED: u64 = 0x1344_2027_0101;

/// A small deterministic generator, so the cases are the same every run.
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }

    fn pick<T: Clone>(&mut self, from: &[T]) -> T {
        from[self.below(from.len())].clone()
    }
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "lattice-settings-catalog-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn installed() -> Installed {
    Installed {
        fonts: vec!["Menlo".into(), "Georgia".into()],
        themes: vec!["dev.lattice.rose".into()],
    }
}

/// A value the setting takes.
fn valid(rng: &mut Rng, accepts: Accepts) -> Value {
    match accepts {
        Accepts::Switch => json!(rng.below(2) == 0),
        Accepts::OneOf(tags) => json!(rng.pick(&tags())),
        Accepts::Range(min, max) => {
            // Whole numbers suit every range but the line heights.
            if max <= 2.4 {
                json!((min * 20. + rng.below(((max - min) * 20.) as usize + 1) as f64) / 20.)
            } else {
                let low = if min == 0. { 2. } else { min };
                json!(low as i64 + rng.below((max - low) as usize + 1) as i64)
            }
        }
        Accepts::Steps(steps) => json!(rng.pick(&steps())),
        Accepts::Font => json!(rng.pick(&["", "Menlo", "Georgia"])),
        Accepts::Theme => json!(rng.pick(&["", "dev.lattice.rose"])),
        Accepts::Accent => json!(rng.pick(&["theme", "blue", "teal", "#3a7d5c"])),
        Accepts::Template => json!(rng.pick(&["\\cite{key}", "~\\autocite{key}"])),
    }
}

fn settable() -> Vec<&'static Item> {
    ITEMS
        .iter()
        .filter(|item| matches!(item.access, Access::Agent(_)) && !item.in_project())
        .collect()
}

fn random_edits(rng: &mut Rng, from: &[&'static Item]) -> Vec<(String, Value)> {
    (0..1 + rng.below(4))
        .map(|_| {
            let item = rng.pick(from);
            let Access::Agent(accepts) = item.access else {
                unreachable!()
            };
            let value = if rng.below(6) == 0 {
                json!(DEFAULT)
            } else {
                valid(rng, accepts)
            };
            (item.id.to_owned(), value)
        })
        .collect()
}

/// A file as a writer may hold it: none, or some settings of their own.
fn random_start(rng: &mut Rng, path: &Path) -> Settings {
    let _ = std::fs::remove_file(path);
    let mut settings = Settings::default();
    if rng.below(4) == 0 {
        return settings;
    }
    write(path, &settings).unwrap();
    for _ in 0..rng.below(3) {
        settings = plan(&settings, &random_edits(rng, &settable()), &installed())
            .unwrap()
            .settings;
        write(path, &settings).unwrap();
    }
    settings
}

/// One agent change made as the app makes it.
fn agent_change(
    history: &mut Interface,
    path: &Path,
    current: &mut Settings,
    edits: &[(String, Value)],
) -> Option<u64> {
    let planned = plan(current, edits, &installed()).unwrap();
    let before = std::fs::read_to_string(path).ok();
    let deltas = apply(Some(path), current, &planned).unwrap();
    *current = planned.settings;
    let file = (!deltas.is_empty()).then(|| FileText {
        before,
        after: std::fs::read_to_string(path).unwrap(),
    });
    history.record(
        Actor::Agent("test".into()),
        1,
        &[],
        Some("bigger".into()),
        deltas,
        file,
    )
}

/// The change taken back as the app takes it back; returns the ids kept.
fn take_back(history: &mut Interface, path: &Path, current: &mut Settings, id: u64) -> Vec<String> {
    let entry = history.history.iter().find(|e| e.id == id).unwrap().clone();
    assert!(history.revert(id));
    match &entry.file {
        Some(file) if untouched(path, file, &entry.settings) => {
            *current = restore_text(path, file).unwrap();
            Vec::new()
        }
        _ => {
            let (settings, kept) = restore_keys(Some(path), current, &entry.settings).unwrap();
            *current = settings;
            kept
        }
    }
}

#[test]
fn a_setting_only_the_writer_changes_never_changes_and_refuses_the_whole_call() {
    let mut rng = Rng(SEED);
    let dir = scratch("locked");
    let path = file_in(&dir);
    let user: Vec<&str> = ITEMS
        .iter()
        .filter(|item| matches!(item.access, Access::User))
        .map(|item| item.id)
        .chain([
            "terminal",
            "appearance",
            "runCommands.py",
            "nothing.here",
            "userSet",
        ])
        .collect();
    let values = [
        json!(true),
        json!(false),
        json!(DEFAULT),
        json!("always"),
        json!("/bin/sh"),
        json!({ "shell": "/bin/sh" }),
        Value::Null,
    ];
    for case in 0..600 {
        let current = random_start(&mut rng, &path);
        let stored = std::fs::read_to_string(&path).ok();
        let mut edits = random_edits(&mut rng, &settable());
        edits.retain(|_| rng.below(3) != 0);
        let locked = rng.pick(&user).to_owned();
        edits.insert(
            rng.below(edits.len() + 1),
            (locked.clone(), rng.pick(&values)),
        );
        let refused = plan(&current, &edits, &installed());
        assert!(refused.is_err(), "case {case}: {locked} was accepted");
        assert_eq!(std::fs::read_to_string(&path).ok(), stored, "case {case}");
        // Without it, the edits change only what an agent may.
        edits.retain(|(id, _)| *id != locked);
        let planned = plan(&current, &edits, &installed()).unwrap();
        let (before, after) = (current.to_value(), planned.settings.to_value());
        for item in ITEMS
            .iter()
            .filter(|item| matches!(item.access, Access::User))
        {
            assert_eq!(
                at(&before, item.id),
                at(&after, item.id),
                "{case}: {}",
                item.id
            );
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_change_taken_back_leaves_the_file_byte_for_byte() {
    let mut rng = Rng(SEED);
    let dir = scratch("bytes");
    let path = file_in(&dir);
    for case in 0..600 {
        let mut current = random_start(&mut rng, &path);
        let mut history = Interface::default();
        let start = std::fs::read_to_string(&path).ok();
        let settings = current.clone();
        let mut made = Vec::new();
        for _ in 0..1 + rng.below(3) {
            let edits = random_edits(&mut rng, &settable());
            made.extend(agent_change(&mut history, &path, &mut current, &edits));
        }
        // The history as a restart reads it.
        let mut history_read = Interface::default();
        history_read.load_history(&history.history_text());
        for id in made.into_iter().rev() {
            let kept = take_back(&mut history_read, &path, &mut current, id);
            assert!(kept.is_empty(), "case {case}: kept {kept:?}");
        }
        assert_eq!(std::fs::read_to_string(&path).ok(), start, "case {case}");
        assert_eq!(current, settings, "case {case}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn taking_a_change_back_keeps_what_the_writer_chose_since() {
    let mut rng = Rng(SEED);
    let dir = scratch("later");
    let path = file_in(&dir);
    // Few settings, so the writer often chooses one the agent set, and
    // several of the terminal's, which share one `userSet` mark.
    let few: Vec<&'static Item> = [
        "appearance.editorFontSize",
        "appearance.tint",
        "autoBuildMode",
        "terminal.cursor",
        "terminal.ligatures",
    ]
    .iter()
    .map(|id| item(id).unwrap())
    .collect();
    for case in 0..800 {
        let mut current = random_start(&mut rng, &path);
        let mut history = Interface::default();
        let edits = random_edits(&mut rng, &few);
        let Some(id) = agent_change(&mut history, &path, &mut current, &edits) else {
            continue;
        };
        let mut chosen = std::collections::BTreeMap::new();
        for _ in 0..1 + rng.below(4) {
            let planned = plan(&current, &random_edits(&mut rng, &few), &installed()).unwrap();
            write(&path, &planned.settings).unwrap();
            history.writer_chose(&current, &planned.settings);
            for id in &planned.changed {
                chosen.insert(*id, value(&planned.settings, id));
            }
            current = planned.settings;
        }
        take_back(&mut history, &path, &mut current, id);
        let stored = read(&path).unwrap();
        let text: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        for (id, expected) in &chosen {
            // A value the writer set, even one back to the agent's, stays.
            assert_eq!(value(&stored, id), *expected, "case {case}: {id}");
            let unit = if id.starts_with("terminal.") {
                "terminal"
            } else {
                id
            };
            assert!(
                text[USER_SET_KEY]
                    .as_array()
                    .is_some_and(|set| set.iter().any(|k| k == unit)),
                "case {case}: {unit} is no longer the writer's",
            );
        }
        assert_eq!(stored, current, "case {case}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn every_setting_is_in_the_catalog_or_excluded_with_why() {
    let file = Settings::default().to_value();
    let mut paths = Vec::new();
    for (key, value) in file.as_object().unwrap() {
        match (key.as_str(), value.as_object()) {
            ("appearance" | "terminal", Some(inner)) => {
                paths.extend(inner.keys().map(|name| format!("{key}.{name}")));
            }
            _ => paths.push(key.clone()),
        }
    }
    for path in &paths {
        let listed = item(path).is_some();
        let excluded = EXCLUDED
            .iter()
            .any(|(id, why)| id == path && !why.is_empty());
        assert!(
            listed != excluded,
            "{path}: in the catalog {listed}, excluded {excluded}"
        );
    }
    for (id, _) in EXCLUDED {
        assert!(paths.iter().any(|path| path == id), "{id} is not a setting");
    }
    // An agent's setting is a real one: its default reads and it accepts it.
    for item in ITEMS {
        let Access::Agent(accepts) = item.access else {
            continue;
        };
        if item.in_project() {
            continue;
        }
        assert!(paths.iter().any(|path| path == item.id), "{}", item.id);
        check(accepts, &value(&Settings::default(), item.id), &installed())
            .unwrap_or_else(|why| panic!("{}: {why}", item.id));
    }
}
