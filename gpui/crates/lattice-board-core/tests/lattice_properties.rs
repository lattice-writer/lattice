// Lattice's checks of the board file across cases: what is written reads back
// (random cases, as the values have no end), and a merge of two edits keeps
// both (every case up to a bound).

use lattice_board_core::board::new_element::{ElementOpts, new_element};
use lattice_board_core::board::types::{Element, ElementType};
use lattice_board_core::whiteboard::Board;
use serde_json::{Value, json};
use std::collections::BTreeMap;

const SEED: u64 = 0x1a77_1ce5;
const CASES: u64 = 2000;

/// SplitMix64.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn chance(&mut self) -> bool {
        self.below(2) == 0
    }
    fn number(&mut self) -> f64 {
        (self.below(2_000_000_000) as f64 - 1e9) / [1., 7., 1000.][self.below(3) as usize]
    }
    fn word(&mut self) -> String {
        let letters = ['a', 'Z', '0', ' ', '"', '\\', '\n', '中', 'م', '😀', '<'];
        (0..self.below(6))
            .map(|_| letters[self.below(letters.len() as u64) as usize])
            .collect()
    }
    fn value(&mut self) -> Value {
        match self.below(6) {
            0 => json!(self.next()),
            1 => json!(-(self.next() as i64 >> 1).abs()),
            2 => json!(self.number()),
            3 => json!(self.word()),
            4 => json!([self.chance(), null]),
            _ => json!({ "nested": [self.next()] }),
        }
    }
}

/// An element as a file holds it, with the fields a save must keep.
fn element(rng: &mut Rng, i: u64) -> Value {
    let kinds = [
        "rectangle",
        "ellipse",
        "diamond",
        "text",
        "freedraw",
        "image",
        "frame",
    ];
    let kind = kinds[rng.below(kinds.len() as u64) as usize];
    let mut e = json!({
        "id": format!("e{i}"),
        "type": kind,
        "x": rng.number(),
        "y": rng.number(),
        "width": rng.below(100_000) as f64 / 8. + 1.,
        "height": rng.below(100_000) as f64 / 8. + 1.,
        "angle": rng.below(6000) as f64 / 1000.,
        "seed": rng.below(1 << 31),
        "version": rng.below(1000) + 1,
        "versionNonce": rng.below(1 << 31),
        "index": format!("a{i}"),
        "locked": rng.chance(),
        "groupIds": if rng.chance() { json!([format!("g{}", rng.below(3))]) } else { json!([]) },
    });
    let map = e.as_object_mut().unwrap();
    if rng.chance() {
        map.insert("customData".into(), json!({ "mine": rng.value() }));
    }
    if rng.chance() {
        map.insert("fromAnotherProgram".into(), rng.value());
    }
    match kind {
        "text" => {
            let text = format!("t{}", rng.word());
            map.insert("text".into(), json!(text));
            map.insert("originalText".into(), json!(text));
        }
        "freedraw" => {
            // a stroke of one point is dropped as too small to see
            let points: Vec<Value> = (0..rng.below(4) + 2)
                .map(|n| json!([n as f64 * 3., n as f64 * -2.]))
                .collect();
            map.insert("points".into(), json!(points));
        }
        "image" => {
            map.insert("fileId".into(), json!(format!("f{}", rng.below(2))));
            map.insert("status".into(), json!("saved"));
        }
        _ => {}
    }
    e
}

/// The same JSON as JavaScript sees it: a save writes a whole number without
/// its point (3.0 as 3). Integers are compared exactly, past 2^53 too.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) if x.is_f64() || y.is_f64() => {
            x.as_f64() == y.as_f64()
        }
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len() && a.iter().all(|(k, a)| b.get(k).is_some_and(|b| same(a, b)))
        }
        _ => a == b,
    }
}

/// Rule: a saved board holds every element, every picture an element shows,
/// the canvas settings and the unknown fields, and reading it changes nothing.
#[test]
fn property_a_saved_board_reads_back_what_was_written() {
    let mut rng = Rng(SEED);
    for case in 0..CASES {
        let elements: Vec<Value> = (0..rng.below(7)).map(|i| element(&mut rng, i)).collect();
        let mut files = serde_json::Map::new();
        for i in 0..2 {
            files.insert(
                format!("f{i}"),
                json!({ "id": format!("f{i}"), "mimeType": "image/png", "dataURL": format!("data:image/png;base64,{}", rng.below(1000)), "created": rng.below(1000), "alien": rng.value() }),
            );
        }
        let locked: serde_json::Map<String, Value> = elements
            .iter()
            .filter(|e| e["locked"] == true)
            .filter_map(|e| e["groupIds"][0].as_str())
            .map(|g| (g.to_string(), json!(true)))
            .collect();
        let file = json!({
            "type": "excalidraw", "version": 2, "elements": elements, "files": files,
            "appState": { "viewBackgroundColor": "#a1b2c3", "gridSize": rng.below(50) + 1, "gridStep": rng.below(9) + 1, "gridModeEnabled": rng.chance(), "lockedMultiSelections": locked },
        });
        let saved = Board::from_file(&file.to_string()).unwrap().file_json();
        // reading what was saved and saving again changes nothing
        assert_eq!(
            Board::from_file(&saved).unwrap().file_json(),
            saved,
            "case {case}: {file}"
        );
        let written: Value = serde_json::from_str(&saved).unwrap();
        let out: BTreeMap<&str, &Value> = written["elements"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| (e["id"].as_str().unwrap(), e))
            .collect();
        assert_eq!(out.len(), elements.len(), "case {case}: {file}");
        for e in &elements {
            let saved = out[e["id"].as_str().unwrap()];
            for (key, value) in e.as_object().unwrap() {
                assert!(
                    same(value, &saved[key]),
                    "case {case}: {key} {value} became {}",
                    saved[key]
                );
            }
        }
        for e in elements.iter().filter(|e| e["type"] == "image") {
            let id = e["fileId"].as_str().unwrap();
            for key in ["dataURL", "alien"] {
                assert!(
                    same(&written["files"][id][key], &files[id][key]),
                    "case {case}: {key}"
                );
            }
        }
        let app = &written["appState"];
        for key in [
            "viewBackgroundColor",
            "gridSize",
            "gridStep",
            "gridModeEnabled",
        ] {
            assert_eq!(app[key], file["appState"][key], "case {case}: {key}");
        }
        if !locked.is_empty() {
            assert_eq!(
                app["lockedMultiSelections"],
                Value::Object(locked),
                "case {case}"
            );
        }
    }
}

fn rect(id: String, x: f64, index: String) -> Element {
    let mut e = new_element(
        ElementType::Rectangle,
        ElementOpts {
            x,
            ..Default::default()
        },
    );
    e.id = id;
    e.version = 1;
    e.version_nonce = 1;
    e.index = Some(index);
    e
}

/// Rule: when the open board and the file changed different elements, the
/// merge holds every one of those changes and nothing else. Every choice of
/// what happened to each of up to 4 shared elements, with 0 to 2 elements
/// added on each side.
#[test]
fn every_merge_of_different_elements_keeps_both_sides_changes() {
    let cases = (0..=4u32).flat_map(|shared| {
        (0..6u32.pow(shared))
            .flat_map(move |what| (0..9).map(move |added| (shared, what, added / 3, added % 3)))
    });
    let mut tried = 0;
    for (shared, what, here, there) in cases {
        let case = (shared, what, here, there);
        tried += 1;
        let base: Vec<Element> = (0..shared)
            .map(|i| rect(format!("b{i}"), 0., format!("a{i}")))
            .collect();
        let (mut local, mut remote) = (base.clone(), vec![]);
        let mut expected: BTreeMap<String, f64> = BTreeMap::new();
        for (i, e) in base.iter().enumerate() {
            let mut theirs = Some(e.clone());
            let mut result = Some(0.);
            match what / 6u32.pow(i as u32) % 6 {
                // untouched
                0 => {}
                // edited here
                1 => {
                    local[i].x = 1.;
                    local[i].version = 2;
                    result = Some(1.);
                }
                // deleted here
                2 => {
                    local[i].is_deleted = true;
                    local[i].version = 2;
                    result = None;
                }
                // edited outside, as the app would write it
                3 => {
                    let t = theirs.as_mut().unwrap();
                    t.x = 2.;
                    t.version = 2;
                    result = Some(2.);
                }
                // edited outside by a program that leaves the version alone
                4 => {
                    theirs.as_mut().unwrap().x = 3.;
                    result = Some(3.);
                }
                // deleted outside
                _ => {
                    theirs = None;
                    result = None;
                }
            }
            remote.extend(theirs);
            if let Some(x) = result {
                expected.insert(e.id.clone(), x);
            }
        }
        for i in 0..here {
            local.push(rect(format!("here{i}"), 4., format!("b{i}")));
            expected.insert(format!("here{i}"), 4.);
        }
        for i in 0..there {
            remote.push(rect(format!("there{i}"), 5., format!("c{i}")));
            expected.insert(format!("there{i}"), 5.);
        }
        let base = Board {
            elements: base,
            ..Default::default()
        };
        let mut remote = Board {
            elements: remote,
            ..Default::default()
        };
        let merged: BTreeMap<String, f64> = Board::reconcile(&local, &base, &mut remote)
            .into_iter()
            .filter(|e| !e.is_deleted)
            .map(|e| (e.id, e.x))
            .collect();
        assert_eq!(merged, expected, "case {case:?}");
    }
    assert_eq!(tried, (1 + 6 + 36 + 216 + 1296) * 9);
}
