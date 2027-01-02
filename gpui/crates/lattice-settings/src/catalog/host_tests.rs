//! The change and take-back order the app runs ([`agent_change`],
//! [`take_back`]) over a stand-in host, and the order rules over every short
//! sequence of agent changes, writer changes and take-backs.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

use serde_json::{Value, json};

use super::{
    tests::{installed, scratch},
    *,
};
use crate::{
    TitlebarTool, USER_SET_KEY, file_in,
    interface::{Actor, Interface},
    read, write,
};

/// A window's settings, history and open project, kept as the app keeps them.
pub(super) struct TestHost {
    pub path: PathBuf,
    pub settings: Settings,
    pub history: Interface,
    pub project: BTreeMap<String, Value>,
    /// A project setting that cannot be written.
    pub read_only: Option<&'static str>,
}

pub(super) const ROOT: &str = "/paper";

impl TestHost {
    /// Over the file at `path`, holding `settings`.
    pub fn new(path: &Path, settings: Settings) -> Self {
        Self {
            path: path.to_path_buf(),
            settings,
            history: Interface::default(),
            project: BTreeMap::from([
                ("project.engine".to_string(), json!("pdf")),
                ("project.stopOnFirstError".to_string(), json!(false)),
            ]),
            read_only: None,
        }
    }

    /// Default settings, written.
    pub fn defaults(path: &Path) -> Self {
        let _ = std::fs::remove_file(path);
        write(path, &Settings::default()).unwrap();
        Self::new(path, Settings::default())
    }

    pub fn text(&self) -> Option<String> {
        std::fs::read_to_string(&self.path).ok()
    }

    pub fn marks(&self) -> Vec<String> {
        let file: Value =
            serde_json::from_str(&self.text().unwrap_or_default()).unwrap_or_default();
        let mut marks: Vec<String> = file[USER_SET_KEY]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|key| key.as_str().map(str::to_owned))
            .collect();
        marks.sort();
        marks
    }

    /// One agent's call, as the app makes it.
    pub fn agent(&mut self, set: &[(&str, Value)]) -> Result<Option<u64>, String> {
        let set: Vec<(String, Value)> = set
            .iter()
            .map(|(id, value)| ((*id).to_owned(), value.clone()))
            .collect();
        self.agent_edits(&set)
    }

    pub fn agent_edits(&mut self, set: &[(String, Value)]) -> Result<Option<u64>, String> {
        let (edits, plan) = request(set, &self.history, &self.settings, &installed(), true)?;
        agent_change(
            self,
            AgentChange {
                by: Actor::Agent("test".into()),
                words: Some("bigger".into()),
                edits,
                plan,
                root: Some(ROOT.into()),
            },
            1,
        )
    }

    /// The writer's own choice of a setting.
    pub fn writer(&mut self, set: &[(String, Value)]) -> Vec<&'static str> {
        let planned = plan(&self.settings, set, &installed()).unwrap();
        write(&self.path, &planned.settings).unwrap();
        self.history.writer_chose(&self.settings, &planned.settings);
        self.settings = planned.settings;
        planned.changed
    }
}

impl Host for TestHost {
    fn path(&self) -> Option<PathBuf> {
        Some(self.path.clone())
    }

    fn settings(&mut self) -> Settings {
        self.settings.clone()
    }

    fn replace(&mut self, settings: Settings) {
        self.settings = settings;
    }

    fn history(&mut self) -> &mut Interface {
        &mut self.history
    }

    /// The app carries the title bar's tools into the file.
    fn changed(&mut self) {
        let tools = if self.history.hidden("titlebar.git") {
            vec![TitlebarTool::Git]
        } else {
            Vec::new()
        };
        if self.settings.appearance.hidden_titlebar_tools != tools {
            self.settings.appearance.hidden_titlebar_tools = tools;
            write(&self.path, &self.settings).unwrap();
        }
    }

    fn save_history(&mut self) {}

    fn project_value(&mut self, _: &Path, id: &str) -> Result<Value, String> {
        self.project
            .get(id)
            .cloned()
            .ok_or_else(|| format!("{id}: unread"))
    }

    fn write_project(&mut self, _: &Path, id: &str, value: &Value) -> Result<(), String> {
        if self.read_only == Some(id) {
            return Err("read-only".to_string());
        }
        self.project.insert(id.to_owned(), value.clone());
        Ok(())
    }
}

const FONT: &str = "appearance.editorFontSize";

#[test]
fn an_earlier_file_that_is_not_what_was_in_use_never_comes_back() {
    let dir = scratch("unreadable");
    let path = file_in(&dir);
    // Unreadable, from a newer version, or deleted under the settings.
    let texts = [
        Some("{ not json"),
        Some(r#"{"version":99,"autoBuildMode":"off"}"#),
        None,
    ];
    for (case, text) in texts.iter().enumerate() {
        match text {
            Some(text) => std::fs::write(&path, text).unwrap(),
            None => std::fs::remove_file(&path).unwrap(),
        }
        let mut own = Settings::default();
        own.appearance.editor_font_size = 13.0;
        own.save_full_text = false;
        let mut host = TestHost::new(&path, own.clone());
        let id = host.agent(&[(FONT, json!(18))]).unwrap().unwrap();
        assert_eq!(take_back(&mut host, id), Ok(Vec::new()), "case {case}");
        assert_eq!(host.settings, own, "case {case}");
        assert_eq!(read(&path), Some(own), "case {case}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_take_back_that_cannot_write_says_so_and_changes_nothing() {
    let dir = scratch("unwritable");
    let path = file_in(&dir);
    let mut host = TestHost::defaults(&path);
    let id = host
        .agent(&[(FONT, json!(18)), ("project.engine", json!("xelatex"))])
        .unwrap()
        .unwrap();
    let (changed, text) = (host.settings.clone(), host.text());
    let check = |host: &mut TestHost| {
        assert!(take_back(host, id).is_err());
        assert!(!host.history.history.iter().any(|entry| entry.reverted));
        assert_eq!(host.settings, changed);
        assert_eq!(host.text(), text);
        assert_eq!(host.project["project.engine"], "xelatex");
    };
    // The project's file is read-only.
    host.read_only = Some("project.engine");
    check(&mut host);
    // `settings.json` cannot be written, after the project's was.
    host.read_only = None;
    let partial = path.with_extension("json.partial");
    std::fs::create_dir(&partial).unwrap();
    check(&mut host);
    std::fs::remove_dir(&partial).unwrap();
    assert_eq!(take_back(&mut host, id), Ok(Vec::new()));
    assert_eq!(host.project["project.engine"], "pdf");
    assert_eq!(
        take_back(&mut host, id),
        Err(format!("There is no change {id} to undo."))
    );
    assert!(take_back(&mut host, id + 100).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_project_setting_that_cannot_be_written_leaves_nothing_changed() {
    let dir = scratch("project");
    let path = file_in(&dir);
    let mut host = TestHost::defaults(&path);
    let (start, project) = (host.text(), host.project.clone());
    host.read_only = Some("project.stopOnFirstError");
    let refused = host.agent(&[
        ("project.engine", json!("xelatex")),
        ("project.stopOnFirstError", json!(true)),
        (FONT, json!(18)),
    ]);
    assert!(refused.is_err());
    // A value that cannot be read refuses too, after the first was written.
    host.read_only = None;
    host.project.remove("project.stopOnFirstError");
    let refused = host.agent(&[
        ("project.engine", json!("xelatex")),
        ("project.stopOnFirstError", json!(true)),
    ]);
    assert!(refused.is_err());
    assert_eq!(host.project["project.engine"], project["project.engine"]);
    assert_eq!(host.text(), start);
    assert!(host.history.history.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_project_setting_the_writer_chose_since_stays() {
    let dir = scratch("project-kept");
    let path = file_in(&dir);
    let mut host = TestHost::defaults(&path);
    let id = host
        .agent(&[("project.engine", json!("xelatex"))])
        .unwrap()
        .unwrap();
    host.project
        .insert("project.engine".into(), json!("lualatex"));
    host.history.writer_chose_project(ROOT, "project.engine");
    let kept = take_back(&mut host, id).unwrap();
    assert_eq!(
        kept,
        vec![Kept {
            id: "project.engine".into(),
            later: None
        }]
    );
    assert_eq!(host.project["project.engine"], "lualatex");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_title_bar_place_and_a_setting_come_back_byte_for_byte() {
    let dir = scratch("tools");
    let path = file_in(&dir);
    let mut host = TestHost::defaults(&path);
    let start = host.text();
    let id = host
        .agent(&[("titlebar.git", json!("hidden")), (FONT, json!(18))])
        .unwrap()
        .unwrap();
    assert_eq!(
        host.settings.appearance.hidden_titlebar_tools,
        vec![TitlebarTool::Git]
    );
    assert_eq!(take_back(&mut host, id), Ok(Vec::new()));
    assert_eq!(host.text(), start);
    assert_eq!(host.settings, Settings::default());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn one_refused_id_among_places_and_colors_refuses_the_whole_call() {
    let dir = scratch("mixed");
    let path = file_in(&dir);
    let mut host = TestHost::defaults(&path);
    let start = host.text();
    for bad in [
        ("mcpAgents", json!(true)),
        ("region.nowhere.light", json!("#000000")),
        ("interface", json!("hidden")),
    ] {
        let refused = host.agent(&[
            ("titlebar.git", json!("hidden")),
            (FONT, json!(18)),
            bad.clone(),
        ]);
        assert!(refused.is_err(), "{bad:?}");
    }
    assert_eq!(host.text(), start);
    assert!(host.history.history.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_earlier_change_taken_back_first_is_held_by_the_later_one() {
    let dir = scratch("overlap");
    let path = file_in(&dir);
    for set in [
        [(FONT, json!(16)), (FONT, json!(18))],
        [
            ("terminal.cursor", step_value("terminal.cursor", 1)),
            ("terminal.ligatures", step_value("terminal.ligatures", 1)),
        ],
    ] {
        let mut host = TestHost::defaults(&path);
        let first = host.agent(&set[..1]).unwrap().unwrap();
        let second = host.agent(&set[1..]).unwrap().unwrap();
        let later = host.settings.clone();
        let kept = take_back(&mut host, first).unwrap();
        if set[0].0 == set[1].0 {
            assert_eq!(
                kept,
                vec![Kept {
                    id: FONT.into(),
                    later: Some(second)
                }]
            );
            assert_eq!(host.settings, later);
        }
        assert_eq!(take_back(&mut host, second), Ok(Vec::new()));
        assert_eq!(host.settings, Settings::default());
        assert_eq!(host.marks(), Vec::<String>::new());
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// LATT-1347: two values set back and forth, taken back out of order, end
/// at the start.
#[test]
fn values_set_back_and_forth_are_all_taken_back_out_of_order() {
    let dir = scratch("back-and-forth");
    let path = file_in(&dir);
    let mut host = TestHost::defaults(&path);
    let made: Vec<u64> = [15, 16, 15, 16, 15]
        .iter()
        .map(|size| host.agent(&[(FONT, json!(size))]).unwrap().unwrap())
        .collect();
    for n in [2, 3, 5, 1, 4] {
        take_back(&mut host, made[n - 1]).unwrap();
    }
    assert_eq!(host.settings, Settings::default());
    assert_eq!(host.marks(), Vec::<String>::new());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A later change of the shared terminal mark, on another of its settings,
/// still stands when the ones before and after it are taken back.
#[test]
fn a_standing_terminal_change_keeps_the_shared_mark() {
    let dir = scratch("shared-mark");
    let path = file_in(&dir);
    let mut host = TestHost::defaults(&path);
    let made: Vec<u64> = [
        ("terminal.cursor", 1),
        ("terminal.ligatures", 1),
        ("terminal.ligatures", 0),
    ]
    .iter()
    .map(|&(id, n)| host.agent(&[(id, step_value(id, n))]).unwrap().unwrap())
    .collect();
    // The first goes back while the ligatures read as they did before it.
    for n in [1, 3] {
        take_back(&mut host, made[n - 1]).unwrap();
        assert_eq!(host.marks(), ["terminal"], "after taking back {n}");
    }
    take_back(&mut host, made[1]).unwrap();
    assert_eq!(host.marks(), Vec::<String>::new());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The marks the file should hold: for what the writer chose, and for every
/// agent change not taken back.
fn expected_marks(host: &TestHost, chosen: &BTreeMap<&str, Value>) -> Vec<String> {
    let standing = host
        .history
        .history
        .iter()
        .filter(|entry| !entry.reverted)
        .flat_map(|entry| entry.settings.iter())
        .filter(|delta| delta.root.is_none())
        .map(|delta| delta.id.as_str());
    let units: BTreeSet<&str> = chosen
        .keys()
        .copied()
        .chain(standing)
        .map(|id| {
            if id.starts_with("terminal.") {
                "terminal"
            } else {
                id
            }
        })
        .collect();
    units.into_iter().map(str::to_owned).collect()
}

/// One step of a sequence.
#[derive(Clone, Copy, Debug)]
enum Op {
    Agent(&'static str, u8),
    Writer(&'static str, u8),
    /// Take back the n-th change made.
    Back(usize),
}

/// The values a step sets: 0 is the default.
fn step_value(id: &str, n: u8) -> Value {
    match (id, n) {
        (FONT, n) => {
            let default = value(&Settings::default(), id).as_f64().unwrap();
            json!(default as u64 + u64::from(n))
        }
        ("terminal.cursor", 0) => value(&Settings::default(), id),
        ("terminal.cursor", _) => json!("block"),
        (_, 0) => value(&Settings::default(), id),
        _ => json!(!value(&Settings::default(), id).as_bool().unwrap()),
    }
}

/// LATT-1347: over every sequence of up to four steps, then every change
/// left taken back in either order, each setting ends as the writer last
/// chose it, else as it started. After every step and take-back it is marked
/// the writer's exactly while the writer chose something of it or an agent's
/// change of it stands.
#[test]
fn every_short_order_of_changes_ends_where_the_writer_left_it() {
    use Op::*;
    const OPS: [Op; 9] = [
        Agent(FONT, 1),
        Agent(FONT, 2),
        Agent("terminal.cursor", 1),
        Agent("terminal.ligatures", 1),
        Writer(FONT, 3),
        Writer(FONT, 1),
        Writer("terminal.ligatures", 0),
        Back(0),
        Back(1),
    ];
    let dir = scratch("orders");
    let path = file_in(&dir);
    // Each of the agent's steps changes something on its own.
    for op in OPS {
        if let Agent(id, n) = op {
            let mut host = TestHost::defaults(&path);
            let made = host.agent(&[(id, step_value(id, n))]).unwrap();
            assert!(made.is_some(), "{op:?} sets the default");
        }
    }
    let (mut sequences, mut length) = (Vec::new(), vec![Vec::new()]);
    for _ in 0..4 {
        length = length
            .iter()
            .flat_map(|sequence: &Vec<Op>| {
                OPS.iter()
                    .map(move |op| sequence.iter().copied().chain([*op]).collect())
            })
            .collect();
        sequences.extend(length.iter().cloned());
    }
    for sequence in &sequences {
        for newest_first in [true, false] {
            let mut host = TestHost::defaults(&path);
            let start = host.text();
            let mut made = Vec::new();
            let mut chosen: BTreeMap<&str, Value> = BTreeMap::new();
            for op in sequence {
                match *op {
                    Agent(id, n) => {
                        made.extend(host.agent(&[(id, step_value(id, n))]).unwrap());
                    }
                    Writer(id, n) => {
                        for id in host.writer(&[(id.to_owned(), step_value(id, n))]) {
                            chosen.insert(id, value(&host.settings, id));
                        }
                    }
                    Back(k) => {
                        if let Some(id) = made.get(k) {
                            // Refused when it was already taken back.
                            let _ = take_back(&mut host, *id);
                        }
                    }
                }
                assert_eq!(
                    host.marks(),
                    expected_marks(&host, &chosen),
                    "{sequence:?}, at {op:?}"
                );
            }
            let mut left: Vec<u64> = host
                .history
                .history
                .iter()
                .filter(|entry| !entry.reverted)
                .map(|entry| entry.id)
                .collect();
            left.sort_unstable();
            if newest_first {
                left.reverse();
            }
            let case = format!("{sequence:?}, newest first {newest_first}");
            for id in left {
                take_back(&mut host, id).unwrap();
                assert_eq!(
                    host.marks(),
                    expected_marks(&host, &chosen),
                    "{case}: after taking back {id}"
                );
            }
            for id in [FONT, "terminal.cursor", "terminal.ligatures"] {
                let expected = chosen
                    .get(id)
                    .cloned()
                    .unwrap_or_else(|| value(&Settings::default(), id));
                assert_eq!(value(&host.settings, id), expected, "{case}: {id}");
            }
            assert_eq!(read(&path).as_ref(), Some(&host.settings), "{case}");
            if chosen.is_empty() && newest_first {
                assert_eq!(host.text(), start, "{case}");
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}
